//! Reading and saving text objects for the in-app viewer and editor (SERVER files). Mocked in
//! tests; no UI dependency.

use std::collections::HashMap;

use aws_sdk_s3::primitives::ByteStream;
use aws_sdk_s3::Client;
use aws_smithy_types::date_time::Format;
use aws_smithy_types::error::metadata::ProvideErrorMetadata;
use aws_smithy_types::DateTime;
use serde::Serialize;

use crate::app_error::AppError;
use crate::s3::map_sdk_error;
use crate::text_doc::{decode_text, encode_text, too_large, SaveOutcome, MAX_TEXT_BYTES};

/// The headers a save must carry over so the object keeps them (read at open, sent on the PUT).
/// `expires` is the raw HTTP date text. Tags and storage class are not carried: the SDK needs a separate
/// tagging call for tags, and a PUT without a storage class resets it to STANDARD (known limit).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ObjectHeaders {
    pub cache_control: Option<String>,
    pub content_encoding: Option<String>,
    pub content_disposition: Option<String>,
    pub content_language: Option<String>,
    pub expires: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct S3TextOpen {
    pub text: String,
    pub bom: bool,
    pub size: u64,
    /// Handed back on save: the object must still carry this ETag.
    pub etag: String,
    pub content_type: Option<String>,
    pub metadata: HashMap<String, String>,
    pub headers: ObjectHeaders,
}

/// What a save writes besides the text: the Content-Type and user metadata read at open time.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ObjectMeta {
    pub content_type: Option<String>,
    pub metadata: HashMap<String, String>,
    pub headers: ObjectHeaders,
}

pub fn normalize_etag(etag: &str) -> &str {
    etag.trim().trim_matches('"')
}

pub async fn s3_open(client: &Client, bucket: &str, key: &str) -> Result<S3TextOpen, AppError> {
    let object = client.get_object().bucket(bucket).key(key).send().await.map_err(map_sdk_error)?;
    if let Some(length) = object.content_length().and_then(|length| u64::try_from(length).ok()).filter(|length| *length > MAX_TEXT_BYTES) {
        return Err(too_large(length));
    }
    let etag = object.e_tag().unwrap_or_default().to_string();
    let content_type = object.content_type().map(str::to_string);
    let metadata = object.metadata().cloned().unwrap_or_default();
    let headers = ObjectHeaders {
        cache_control: object.cache_control().map(str::to_string),
        content_encoding: object.content_encoding().map(str::to_string),
        content_disposition: object.content_disposition().map(str::to_string),
        content_language: object.content_language().map(str::to_string),
        expires: object.expires_string().map(str::to_string),
    };
    // The cap is enforced while reading, so a missing or wrong Content-Length cannot make us hold a huge body.
    let mut body = object.body;
    let mut bytes: Vec<u8> = Vec::new();
    while let Some(chunk) = body.try_next().await.map_err(|err| AppError::S3(err.to_string()))? {
        let size = bytes.len() as u64 + chunk.len() as u64;
        if size > MAX_TEXT_BYTES {
            return Err(too_large(size));
        }
        bytes.extend_from_slice(&chunk);
    }
    let doc = decode_text(&bytes)?;
    Ok(S3TextOpen { text: doc.text, bom: doc.bom, size: bytes.len() as u64, etag, content_type, metadata, headers })
}

/// `expected_etag` set: save only if the object still has it (`Changed` otherwise). `create_only`:
/// refuse when the key already exists (Save as copy). Both unset: overwrite.
///
/// With an ETag the object is compared with HEAD first (works on any server) and the PUT also
/// carries `If-Match`, so a change between the two is caught where the server supports it; a server
/// that rejects the header as unsupported gets the same PUT without it.
// ponytail: HEAD then PUT leaves a small window on a server without If-Match; accepted.
#[allow(clippy::too_many_arguments)]
pub async fn s3_save(
    client: &Client,
    bucket: &str,
    key: &str,
    text: &str,
    bom: bool,
    meta: &ObjectMeta,
    expected_etag: Option<&str>,
    create_only: bool,
) -> Result<SaveOutcome, AppError> {
    let head = if expected_etag.is_some() || create_only { Some(head_etag(client, bucket, key).await?) } else { None };
    if create_only && head.as_ref().is_some_and(Option::is_some) {
        return Err(already_exists());
    }
    if let Some(expected) = expected_etag {
        let current = head.flatten();
        if current.as_deref().map(normalize_etag) != Some(normalize_etag(expected)) {
            return Ok(SaveOutcome::Changed);
        }
    }
    let bytes = encode_text(text, bom);
    // An object that had no ETag when opened has nothing to match: no If-Match (an empty one would always fail).
    let mut if_match = expected_etag.filter(|etag| !normalize_etag(etag).is_empty()).map(str::to_string);
    // Save as copy: the PUT itself refuses an existing key, so a copy created between the HEAD and the PUT
    // is not overwritten (where the server honours If-None-Match).
    let mut if_none_match = create_only.then(|| "*".to_string());
    let expires = meta.headers.expires.as_deref().and_then(|text| DateTime::from_str(text, Format::HttpDate).ok());
    loop {
        let request = client
            .put_object()
            .bucket(bucket)
            .key(key)
            .body(ByteStream::from(bytes.clone()))
            .set_if_match(if_match.clone())
            .set_if_none_match(if_none_match.clone())
            .set_content_type(meta.content_type.clone())
            .set_cache_control(meta.headers.cache_control.clone())
            .set_content_encoding(meta.headers.content_encoding.clone())
            .set_content_disposition(meta.headers.content_disposition.clone())
            .set_content_language(meta.headers.content_language.clone())
            .set_expires(expires)
            .set_metadata((!meta.metadata.is_empty()).then(|| meta.metadata.clone()));
        match request.send().await {
            Ok(output) => return Ok(SaveOutcome::Saved { stamp: output.e_tag().unwrap_or_default().to_string() }),
            Err(err) => match err.code() {
                Some("PreconditionFailed") if if_none_match.is_some() => return Err(already_exists()),
                Some("PreconditionFailed") if if_match.is_some() => return Ok(SaveOutcome::Changed),
                Some("NotImplemented" | "XNotImplemented") if if_match.is_some() || if_none_match.is_some() => {
                    if_match = None;
                    if_none_match = None;
                }
                _ => return Err(map_sdk_error(err)),
            },
        }
    }
}

fn already_exists() -> AppError {
    AppError::Invalid("An object with that name already exists.".into())
}

/// The object's ETag, or `None` when it does not exist.
async fn head_etag(client: &Client, bucket: &str, key: &str) -> Result<Option<String>, AppError> {
    match client.head_object().bucket(bucket).key(key).send().await {
        Ok(head) => Ok(Some(head.e_tag().unwrap_or_default().to_string())),
        Err(err) if err.as_service_error().is_some_and(|service| service.is_not_found()) => Ok(None),
        Err(err) => Err(map_sdk_error(err)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    use aws_sdk_s3::operation::get_object::GetObjectOutput;
    use aws_sdk_s3::operation::head_object::HeadObjectOutput;
    use aws_sdk_s3::operation::put_object::{PutObjectError, PutObjectOutput};
    use aws_smithy_mocks::{mock, mock_client, RuleMode};
    use aws_smithy_types::error::metadata::ErrorMetadata;

    fn get(body: &'static [u8], etag: &str) -> GetObjectOutput {
        GetObjectOutput::builder()
            .body(ByteStream::from_static(body))
            .content_length(body.len() as i64)
            .e_tag(etag)
            .content_type("text/csv")
            .metadata("owner", "team-a")
            .build()
    }

    fn precondition_failed() -> PutObjectError {
        PutObjectError::generic(ErrorMetadata::builder().code("PreconditionFailed").message("At least one of the pre-conditions you specified did not hold").build())
    }

    fn meta() -> ObjectMeta {
        ObjectMeta { content_type: Some("text/csv".into()), metadata: HashMap::from([("owner".to_string(), "team-a".to_string())]), headers: ObjectHeaders::default() }
    }

    #[tokio::test]
    async fn open_returns_text_etag_content_type_and_metadata() {
        let rule = mock!(Client::get_object)
            .match_requests(|req| req.bucket() == Some("bkt") && req.key() == Some("d/a.csv"))
            .then_output(|| get(b"\xEF\xBB\xBFa,b\r\n1,2\r\n", "\"abc\""));
        let client = mock_client!(aws_sdk_s3, RuleMode::Sequential, &[&rule]);
        let opened = s3_open(&client, "bkt", "d/a.csv").await.unwrap();
        assert_eq!(opened.text, "a,b\r\n1,2\r\n");
        assert!(opened.bom);
        assert_eq!(opened.etag, "\"abc\"");
        assert_eq!(opened.content_type.as_deref(), Some("text/csv"));
        assert_eq!(opened.metadata.get("owner").map(String::as_str), Some("team-a"));
        assert_eq!(opened.size, 13);
    }

    #[tokio::test]
    async fn open_refuses_an_object_above_the_cap_before_reading_it() {
        let rule = mock!(Client::get_object).then_output(|| {
            GetObjectOutput::builder().body(ByteStream::from_static(b"x")).content_length(MAX_TEXT_BYTES as i64 + 1).e_tag("e").build()
        });
        let client = mock_client!(aws_sdk_s3, RuleMode::Sequential, &[&rule]);
        let err = s3_open(&client, "bkt", "big").await.unwrap_err();
        assert!(err.to_string().contains("up to 5 MiB"), "{err}");
    }

    #[tokio::test]
    async fn open_refuses_binary_content() {
        let rule = mock!(Client::get_object).then_output(|| get(b"PK\x03\x04\0\0", "\"z\""));
        let client = mock_client!(aws_sdk_s3, RuleMode::Sequential, &[&rule]);
        assert!(s3_open(&client, "bkt", "a.zip").await.unwrap_err().to_string().contains("not a text file"));
    }

    #[tokio::test]
    async fn save_carries_content_type_metadata_bom_and_if_match() {
        let head = mock!(Client::head_object).then_output(|| HeadObjectOutput::builder().e_tag("\"abc\"").build());
        let seen = Arc::new(Mutex::new(None));
        let sink = seen.clone();
        let put = mock!(Client::put_object)
            .match_requests(|req| req.bucket() == Some("bkt") && req.key() == Some("d/a.csv"))
            .then_compute_output(move |req| {
                *sink.lock().unwrap() = Some((
                    req.if_match().map(str::to_string),
                    req.content_type().map(str::to_string),
                    req.metadata().cloned().unwrap_or_default(),
                ));
                PutObjectOutput::builder().e_tag("\"new\"").build()
            });
        let client = mock_client!(aws_sdk_s3, RuleMode::MatchAny, &[&head, &put]);
        let outcome = s3_save(&client, "bkt", "d/a.csv", "a,b\n", true, &meta(), Some("\"abc\""), false).await.unwrap();
        assert_eq!(outcome, SaveOutcome::Saved { stamp: "\"new\"".into() });
        let (if_match, content_type, metadata) = seen.lock().unwrap().clone().unwrap();
        assert_eq!(if_match.as_deref(), Some("\"abc\""));
        assert_eq!(content_type.as_deref(), Some("text/csv"));
        assert_eq!(metadata.get("owner").map(String::as_str), Some("team-a"));
    }

    #[tokio::test]
    async fn save_body_is_bom_plus_text() {
        let body = Arc::new(Mutex::new(Vec::new()));
        let sink = body.clone();
        let put = mock!(Client::put_object).then_compute_output(move |req| {
            let bytes = req.body().bytes().map(<[u8]>::to_vec).unwrap_or_default();
            *sink.lock().unwrap() = bytes;
            PutObjectOutput::builder().e_tag("\"n\"").build()
        });
        let client = mock_client!(aws_sdk_s3, RuleMode::MatchAny, &[&put]);
        s3_save(&client, "bkt", "k", "x\r\n", true, &ObjectMeta::default(), None, false).await.unwrap();
        assert_eq!(*body.lock().unwrap(), b"\xEF\xBB\xBFx\r\n");
    }

    #[tokio::test]
    async fn a_changed_etag_is_reported_and_nothing_is_put() {
        let head = mock!(Client::head_object).then_output(|| HeadObjectOutput::builder().e_tag("\"other\"").build());
        let put = mock!(Client::put_object).then_output(|| PutObjectOutput::builder().build());
        let client = mock_client!(aws_sdk_s3, RuleMode::MatchAny, &[&head, &put]);
        let outcome = s3_save(&client, "bkt", "k", "x", false, &meta(), Some("\"abc\""), false).await.unwrap();
        assert_eq!(outcome, SaveOutcome::Changed);
        assert_eq!(put.num_calls(), 0);
    }

    #[tokio::test]
    async fn a_precondition_failure_from_the_server_is_changed_too() {
        let head = mock!(Client::head_object).then_output(|| HeadObjectOutput::builder().e_tag("\"abc\"").build());
        let put = mock!(Client::put_object).then_error(precondition_failed);
        let client = mock_client!(aws_sdk_s3, RuleMode::MatchAny, &[&head, &put]);
        assert_eq!(s3_save(&client, "bkt", "k", "x", false, &meta(), Some("\"abc\""), false).await.unwrap(), SaveOutcome::Changed);
    }

    #[tokio::test]
    async fn a_server_without_if_match_support_falls_back_to_the_head_check() {
        let head = mock!(Client::head_object).then_output(|| HeadObjectOutput::builder().e_tag("\"abc\"").build());
        let calls = Arc::new(Mutex::new(Vec::new()));
        let sink = calls.clone();
        let put = mock!(Client::put_object).then_compute_output(move |req| {
            sink.lock().unwrap().push(req.if_match().is_some());
            PutObjectOutput::builder().e_tag("\"n\"").build()
        });
        let unsupported = mock!(Client::put_object)
            .match_requests(|req| req.if_match().is_some())
            .then_error(|| PutObjectError::generic(ErrorMetadata::builder().code("NotImplemented").build()));
        let client = mock_client!(aws_sdk_s3, RuleMode::MatchAny, &[&head, &unsupported, &put]);
        let outcome = s3_save(&client, "bkt", "k", "x", false, &meta(), Some("\"abc\""), false).await.unwrap();
        assert!(matches!(outcome, SaveOutcome::Saved { .. }));
        assert_eq!(*calls.lock().unwrap(), [false]);
    }

    #[tokio::test]
    async fn overwrite_sends_no_precondition_and_no_head() {
        let head = mock!(Client::head_object).then_output(|| HeadObjectOutput::builder().build());
        let put = mock!(Client::put_object)
            .match_requests(|req| req.if_match().is_none())
            .then_output(|| PutObjectOutput::builder().e_tag("\"n\"").build());
        let client = mock_client!(aws_sdk_s3, RuleMode::MatchAny, &[&head, &put]);
        s3_save(&client, "bkt", "k", "x", false, &meta(), None, false).await.unwrap();
        assert_eq!((head.num_calls(), put.num_calls()), (0, 1));
    }

    #[tokio::test]
    async fn save_as_copy_refuses_an_existing_key() {
        let head = mock!(Client::head_object).then_output(|| HeadObjectOutput::builder().e_tag("\"x\"").build());
        let put = mock!(Client::put_object).then_output(|| PutObjectOutput::builder().build());
        let client = mock_client!(aws_sdk_s3, RuleMode::MatchAny, &[&head, &put]);
        let err = s3_save(&client, "bkt", "k copy", "x", false, &meta(), None, true).await.unwrap_err();
        assert!(matches!(err, AppError::Invalid(_)), "{err}");
        assert_eq!(put.num_calls(), 0);
    }

    #[tokio::test]
    async fn other_save_failures_are_readable_and_carry_no_secret() {
        let put = mock!(Client::put_object).then_error(|| PutObjectError::generic(ErrorMetadata::builder().code("AccessDenied").build()));
        let client = mock_client!(aws_sdk_s3, RuleMode::MatchAny, &[&put]);
        let err = s3_save(&client, "bkt", "k", "x", false, &meta(), None, false).await.unwrap_err();
        assert!(matches!(err, AppError::S3(_)));
        assert_eq!(err.to_string(), "access denied");
    }

    // ---- create-only, headers, empty ETag, streaming cap

    fn recording_put(sink: Arc<Mutex<Vec<(Option<String>, Option<String>)>>>) -> aws_smithy_mocks::Rule {
        mock!(Client::put_object).then_compute_output(move |req| {
            sink.lock().unwrap().push((req.if_match().map(String::from), req.if_none_match().map(String::from)));
            PutObjectOutput::builder().e_tag("\"n\"").build()
        })
    }

    #[tokio::test]
    async fn create_only_sends_if_none_match_star_and_keeps_the_head_check() {
        let head = mock!(Client::head_object).then_error(|| aws_sdk_s3::operation::head_object::HeadObjectError::NotFound(aws_sdk_s3::types::error::NotFound::builder().build()));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let put = recording_put(seen.clone());
        let client = mock_client!(aws_sdk_s3, RuleMode::MatchAny, &[&head, &put]);
        s3_save(&client, "bkt", "copy", "x", false, &ObjectMeta::default(), None, true).await.unwrap();
        assert_eq!(*seen.lock().unwrap(), vec![(None, Some("*".to_string()))]);
        assert_eq!(head.num_calls(), 1);
    }

    #[tokio::test]
    async fn a_412_on_a_create_only_put_is_the_already_exists_error_not_changed() {
        let head = mock!(Client::head_object).then_error(|| aws_sdk_s3::operation::head_object::HeadObjectError::NotFound(aws_sdk_s3::types::error::NotFound::builder().build()));
        let put = mock!(Client::put_object).then_error(precondition_failed);
        let client = mock_client!(aws_sdk_s3, RuleMode::MatchAny, &[&head, &put]);
        let err = s3_save(&client, "bkt", "copy", "x", false, &ObjectMeta::default(), None, true).await.unwrap_err();
        assert!(err.to_string().contains("already exists"), "{err}");
    }

    #[tokio::test]
    async fn a_server_that_rejects_if_none_match_gets_the_same_put_without_it() {
        let head = mock!(Client::head_object).then_error(|| aws_sdk_s3::operation::head_object::HeadObjectError::NotFound(aws_sdk_s3::types::error::NotFound::builder().build()));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let put = recording_put(seen.clone());
        let unsupported = mock!(Client::put_object)
            .match_requests(|req| req.if_none_match().is_some())
            .then_error(|| PutObjectError::generic(ErrorMetadata::builder().code("NotImplemented").build()));
        let client = mock_client!(aws_sdk_s3, RuleMode::MatchAny, &[&head, &unsupported, &put]);
        s3_save(&client, "bkt", "copy", "x", false, &ObjectMeta::default(), None, true).await.unwrap();
        assert_eq!(*seen.lock().unwrap(), vec![(None, None)]);
    }

    #[tokio::test]
    async fn an_object_opened_without_an_etag_is_saved_without_if_match() {
        let head = mock!(Client::head_object).then_output(|| HeadObjectOutput::builder().build());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let put = recording_put(seen.clone());
        let client = mock_client!(aws_sdk_s3, RuleMode::MatchAny, &[&head, &put]);
        let outcome = s3_save(&client, "bkt", "k", "x", false, &ObjectMeta::default(), Some(""), false).await.unwrap();
        assert!(matches!(outcome, SaveOutcome::Saved { .. }));
        assert_eq!(*seen.lock().unwrap(), vec![(None, None)]);
    }

    #[tokio::test]
    async fn the_five_headers_are_read_at_open_and_sent_back_on_save() {
        let get = mock!(Client::get_object).then_output(|| {
            GetObjectOutput::builder()
                .body(ByteStream::from_static(b"a"))
                .cache_control("max-age=60")
                .content_encoding("identity")
                .content_disposition("inline; filename=\"a.txt\"")
                .content_language("en")
                .expires_string("Wed, 21 Oct 2037 07:28:00 GMT")
                .build()
        });
        let client = mock_client!(aws_sdk_s3, RuleMode::MatchAny, &[&get]);
        let opened = s3_open(&client, "bkt", "k").await.unwrap();
        assert_eq!(opened.headers.cache_control.as_deref(), Some("max-age=60"));
        assert_eq!(opened.headers.expires.as_deref(), Some("Wed, 21 Oct 2037 07:28:00 GMT"));

        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        let put = mock!(Client::put_object).then_compute_output(move |req| {
            sink.lock().unwrap().push((
                req.cache_control().map(String::from),
                req.content_encoding().map(String::from),
                req.content_disposition().map(String::from),
                req.content_language().map(String::from),
                req.expires().map(|date| date.secs()),
            ));
            PutObjectOutput::builder().build()
        });
        let client = mock_client!(aws_sdk_s3, RuleMode::MatchAny, &[&put]);
        let meta = ObjectMeta { headers: opened.headers.clone(), ..ObjectMeta::default() };
        s3_save(&client, "bkt", "k", "x", false, &meta, None, false).await.unwrap();
        assert_eq!(
            *seen.lock().unwrap(),
            vec![(Some("max-age=60".into()), Some("identity".into()), Some("inline; filename=\"a.txt\"".into()), Some("en".into()), Some(2_139_722_880))]
        );
    }

    #[tokio::test]
    async fn the_size_cap_is_enforced_while_reading_when_content_length_is_absent() {
        let big = Box::leak(vec![b'a'; MAX_TEXT_BYTES as usize + 1].into_boxed_slice());
        let get = mock!(Client::get_object).then_output(|| GetObjectOutput::builder().body(ByteStream::from_static(big)).build());
        let client = mock_client!(aws_sdk_s3, RuleMode::MatchAny, &[&get]);
        assert!(s3_open(&client, "bkt", "k").await.unwrap_err().to_string().contains("5 MiB"));
        let exact = Box::leak(vec![b'a'; MAX_TEXT_BYTES as usize].into_boxed_slice());
        let get = mock!(Client::get_object).then_output(|| GetObjectOutput::builder().body(ByteStream::from_static(exact)).build());
        let client = mock_client!(aws_sdk_s3, RuleMode::MatchAny, &[&get]);
        assert_eq!(s3_open(&client, "bkt", "k").await.unwrap().size, MAX_TEXT_BYTES);
    }
}
