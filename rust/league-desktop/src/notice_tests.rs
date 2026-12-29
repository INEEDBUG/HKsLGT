use super::*;
use reqwest::header::{AUTHORIZATION, COOKIE, PROXY_AUTHORIZATION};
use ring::{
    rand::SystemRandom,
    signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING},
};
use serde_json::json;

fn sample_payload(channel: Channel, revision: u64) -> Payload {
    Payload {
        schema: 1,
        channel,
        revision,
        notices: vec![Notice {
            id: "notice_1-beta".into(),
            revision: 1,
            published_at: 1_735_689_600_000,
            expires_at: 0,
            title: "维护公告😀".into(),
            body: "第一行\n第二行\"\\\u{2028}结束".into(),
            title_en: "Service notice".into(),
            body_en: "Details".into(),
        }],
    }
}

fn test_signer() -> (EcdsaKeyPair, String) {
    let rng = SystemRandom::new();
    let algorithm = &ECDSA_P256_SHA256_FIXED_SIGNING;
    let bytes = EcdsaKeyPair::generate_pkcs8(algorithm, &rng).unwrap();
    let key = EcdsaKeyPair::from_pkcs8(algorithm, bytes.as_ref(), &rng).unwrap();
    let public_key = STANDARD.encode(key.public_key().as_ref());
    (key, public_key)
}

fn sign(key: &EcdsaKeyPair, payload: Payload) -> Envelope {
    let body = serde_json::to_vec(&payload).unwrap();
    let signature = key.sign(&SystemRandom::new(), &body).unwrap();
    Envelope {
        payload,
        signature: STANDARD.encode(signature.as_ref()),
    }
}

fn parse_value(value: &Value, channel: Channel, key: &str) -> Result<Payload, &'static str> {
    Envelope::parse(&serde_json::to_vec(value).unwrap(), channel, key)
        .map(|envelope| envelope.payload)
}

#[test]
fn canonical_payload_and_fixed_signature_are_verified() {
    let (signer, public_key) = test_signer();
    let payload = sample_payload(Channel::Stable, 7);
    let canonical = concat!(
        r#"{"schema":1,"channel":"stable","revision":7,"notices":[{"id":"notice_1-beta","revision":1,"publishedAt":1735689600000,"expiresAt":0,"title":"维护公告😀","body":"第一行\n第二行\"\\"#,
        "\u{2028}",
        r#"结束","titleEn":"Service notice","bodyEn":"Details"}]}"#,
    );
    assert_eq!(serde_json::to_string(&payload).unwrap(), canonical);
    let feed = sign(&signer, payload.clone());
    let mut value = serde_json::to_value(&feed).unwrap();
    // Incoming object order is insignificant. The verifier restores the publisher's order.
    assert_eq!(
        parse_value(&value, Channel::Stable, &public_key),
        Ok(payload)
    );
    assert_eq!(
        parse_value(&value, Channel::Beta, &public_key),
        Err(INVALID_CHANNEL)
    );
    assert_eq!(
        parse_value(&value, Channel::Stable, "not base64"),
        Err(INVALID_SIGNATURE)
    );
    let (_, different_key) = test_signer();
    assert_eq!(
        parse_value(&value, Channel::Stable, &different_key),
        Err(INVALID_SIGNATURE)
    );
    value["payload"]["notices"][0]["title"] = json!("修改过的标题");
    assert_eq!(
        parse_value(&value, Channel::Stable, &public_key),
        Err(INVALID_SIGNATURE)
    );
    value["signature"] = json!("AQID");
    assert_eq!(
        parse_value(&value, Channel::Stable, &public_key),
        Err(INVALID_SIGNATURE)
    );
}

#[test]
fn wire_objects_require_declared_fields_and_reject_duplicate_keys() {
    let (signer, public_key) = test_signer();
    let feed = sign(&signer, sample_payload(Channel::Beta, 1));
    let value = serde_json::to_value(&feed).unwrap();
    let mut invalid = value.clone();
    invalid["extras"] = json!({});
    assert_eq!(
        parse_value(&invalid, Channel::Beta, &public_key),
        Err(INVALID_FEED)
    );
    let mut invalid = value.clone();
    invalid["payload"]["schemaVersion"] = json!(1);
    assert_eq!(
        parse_value(&invalid, Channel::Beta, &public_key),
        Err(INVALID_FEED)
    );
    let mut invalid = value.clone();
    invalid["payload"]["notices"][0]
        .as_object_mut()
        .unwrap()
        .remove("bodyEn");
    assert_eq!(
        parse_value(&invalid, Channel::Beta, &public_key),
        Err(INVALID_FEED)
    );
    let mut invalid = value.clone();
    invalid["payload"]["notices"][0]["url"] = json!("https://example.com");
    assert_eq!(
        parse_value(&invalid, Channel::Beta, &public_key),
        Err(INVALID_FEED)
    );
    let notice = &value["payload"]["notices"][0];
    let tuple_notice = json!([
        notice["id"],
        notice["revision"],
        notice["publishedAt"],
        notice["expiresAt"],
        notice["title"],
        notice["body"],
        notice["titleEn"],
        notice["bodyEn"],
    ]);
    invalid = value.clone();
    invalid["payload"]["notices"][0] = tuple_notice;
    assert_eq!(
        parse_value(&invalid, Channel::Beta, &public_key),
        Err(INVALID_FEED)
    );
    let tuple_feed = json!([value["payload"], value["signature"]]);
    assert_eq!(
        parse_value(&tuple_feed, Channel::Beta, &public_key),
        Err(INVALID_FEED)
    );
    let encoded = serde_json::to_string(&feed).unwrap();
    let repeated_key = encoded.replacen(r#""schema":1"#, r#""schema":1,"schema":1"#, 1);
    assert_eq!(
        Envelope::parse(repeated_key.as_bytes(), Channel::Beta, &public_key).unwrap_err(),
        INVALID_FEED,
    );
    assert_eq!(
        Envelope::parse(&vec![b' '; BODY_LIMIT + 1], Channel::Beta, &public_key).unwrap_err(),
        INVALID_FEED,
    );
}

#[test]
fn notice_and_feed_validation_enforce_limits() {
    let (signer, public_key) = test_signer();
    let valid = sample_payload(Channel::Stable, MAX_REVISION);
    let record = &valid.notices[0];
    let mut notice = Notice {
        id: "a".repeat(64),
        revision: MAX_REVISION,
        published_at: MAX_TIMESTAMP - 1,
        expires_at: MAX_TIMESTAMP,
        title: "😀".repeat(80),
        body: "文".repeat(3000),
        title_en: String::new(),
        body_en: String::new(),
    };
    assert!(notice.valid());
    notice.title.push('字');
    assert!(!notice.valid());
    notice = Notice {
        body: "a".repeat(3001),
        ..record.clone()
    };
    assert!(!notice.valid());
    notice = Notice {
        title: "Section\u{2028}next".into(),
        ..record.clone()
    };
    assert!(!notice.valid());
    notice = Notice {
        body: "line\tline".into(),
        ..record.clone()
    };
    assert!(!notice.valid());
    notice = Notice {
        title_en: String::new(),
        ..record.clone()
    };
    assert!(!notice.valid());
    notice = Notice {
        id: "../notice".into(),
        ..record.clone()
    };
    assert!(!notice.valid());
    notice = Notice {
        published_at: 0,
        ..record.clone()
    };
    assert!(!notice.valid());
    notice = Notice {
        expires_at: record.published_at,
        ..record.clone()
    };
    assert!(!notice.valid());
    notice = Notice {
        expires_at: MAX_TIMESTAMP + 1,
        ..record.clone()
    };
    assert!(!notice.valid());
    notice = Notice {
        revision: MAX_REVISION + 1,
        ..record.clone()
    };
    assert!(!notice.valid());

    assert!(sign(&signer, valid.clone())
        .verify(Channel::Stable, &public_key)
        .is_ok());
    for invalid in [
        Payload {
            schema: 2,
            ..valid.clone()
        },
        Payload {
            revision: 0,
            ..valid.clone()
        },
        Payload {
            revision: MAX_REVISION + 1,
            ..valid.clone()
        },
        Payload {
            notices: vec![record.clone(); 2],
            ..valid.clone()
        },
        Payload {
            notices: (0..21)
                .map(|id| Notice {
                    id: id.to_string(),
                    ..record.clone()
                })
                .collect(),
            ..valid.clone()
        },
    ] {
        assert_eq!(
            sign(&signer, invalid).verify(Channel::Stable, &public_key),
            Err(INVALID_FEED)
        );
    }
}

#[test]
fn installed_version_selects_the_only_allowed_credential_free_request() {
    let client = build_client().unwrap();
    for (version, channel, file) in [
        ("1.0.0", Channel::Stable, "stable.json"),
        ("1.0.1-beta.3", Channel::Beta, "beta.json"),
    ] {
        assert_eq!(Channel::from_version(version), Ok(channel));
        let request = notice_request(&client, channel, Some(r#"W/"abc""#))
            .build()
            .unwrap();
        assert_eq!(request.method(), reqwest::Method::GET);
        assert_eq!(request.url().scheme(), "https");
        assert_eq!(request.url().host_str(), Some("raw.githubusercontent.com"));
        assert_eq!(
            request.url().path(),
            format!("/INEEDBUG/HKsLGT/announcements/{file}")
        );
        assert!(request.url().query().is_none());
        assert!(request.url().username().is_empty());
        assert!(request.url().password().is_none());
        assert!(!request.headers().contains_key(AUTHORIZATION));
        assert!(!request.headers().contains_key(PROXY_AUTHORIZATION));
        assert!(!request.headers().contains_key(COOKIE));
        assert_eq!(request.headers()[IF_NONE_MATCH], r#"W/"abc""#);
        assert_eq!(
            channel.cache_path(Path::new("notices")),
            Path::new("notices").join(file)
        );
    }
    assert_eq!(Channel::from_version("1.0.1-rc.1"), Err(INVALID_CHANNEL));
    for etag in ["*", "abc", "\"a\",\"b\"", "\"a\"\r\nX-Header: b\""] {
        let request = notice_request(&client, Channel::Stable, Some(etag))
            .build()
            .unwrap();
        assert!(!request.headers().contains_key(IF_NONE_MATCH));
    }
}

#[test]
fn cache_is_atomic_bounded_and_reverified_on_reload() {
    let directory = tempfile::tempdir().unwrap();
    let path = Channel::Stable.cache_path(directory.path());
    let (signer, public_key) = test_signer();
    assert!(CachedFeed::read(&path, Channel::Stable, &public_key).is_none());
    let mut cache = CachedFeed {
        envelope: sign(&signer, sample_payload(Channel::Stable, 2)),
        etag: Some(r#""v2""#.to_owned()),
        checked_at: 123,
    };
    cache.save(&path).unwrap();
    let read = CachedFeed::read(&path, Channel::Stable, &public_key).unwrap();
    assert_eq!(read.envelope.payload, cache.envelope.payload);
    assert_eq!(read.etag.as_deref(), Some(r#""v2""#));
    assert_eq!(read.checked_at, 123);
    assert!(CachedFeed::read(&path, Channel::Beta, &public_key).is_none());

    cache.checked_at = 124;
    cache.etag = Some("invalid".into());
    cache.save(&path).unwrap();
    let read = CachedFeed::read(&path, Channel::Stable, &public_key).unwrap();
    assert_eq!(read.checked_at, 124);
    assert!(read.etag.is_none());
    cache.envelope.payload.notices.clear();
    cache.save(&path).unwrap();
    assert!(CachedFeed::read(&path, Channel::Stable, &public_key).is_none());
    fs::write(&path, vec![b' '; CACHE_LIMIT + 1]).unwrap();
    assert!(CachedFeed::read(&path, Channel::Stable, &public_key).is_none());
}

#[test]
fn refresh_requires_verified_base_for_304_and_rejects_replays() {
    let (signer, _) = test_signer();
    let current_payload = sample_payload(Channel::Beta, 3);
    let mut cached = CachedFeed {
        envelope: sign(&signer, current_payload.clone()),
        etag: Some(r#"W/"v3""#.into()),
        checked_at: 123,
    };
    assert_eq!(
        CachedFeed::updated(None, NoticeResponse::Unchanged, 124).unwrap_err(),
        INVALID_RESPONSE
    );
    let response = CachedFeed::updated(Some(&cached), NoticeResponse::Unchanged, 124).unwrap();
    assert_eq!(response.envelope.payload, current_payload);
    assert_eq!(response.etag, cached.etag);
    assert_eq!(response.checked_at, 124);
    cached.etag = None;
    assert_eq!(
        CachedFeed::updated(Some(&cached), NoticeResponse::Unchanged, 124).unwrap_err(),
        INVALID_RESPONSE
    );
    for payload in [
        sample_payload(Channel::Beta, 2),
        Payload {
            notices: Vec::new(),
            ..current_payload.clone()
        },
    ] {
        let replay = NoticeResponse::Feed(sign(&signer, payload), None);
        assert_eq!(
            CachedFeed::updated(Some(&cached), replay, 124).unwrap_err(),
            ROLLBACK
        );
    }
    let resigned = NoticeResponse::Feed(sign(&signer, current_payload.clone()), None);
    assert_eq!(
        CachedFeed::updated(Some(&cached), resigned, 124)
            .unwrap()
            .envelope
            .payload,
        current_payload
    );
    let emptied = sign(
        &signer,
        Payload {
            revision: 4,
            notices: Vec::new(),
            ..current_payload
        },
    );
    let result =
        CachedFeed::updated(Some(&cached), NoticeResponse::Feed(emptied, None), 124).unwrap();
    assert_eq!(result.envelope.payload.revision, 4);
    assert!(result.envelope.payload.notices.is_empty());
}

#[test]
fn unsaved_payload_remains_visible_and_protects_its_revision() {
    let dir = tempfile::tempdir().unwrap();
    let blocked = dir.path().join("blocked");
    fs::write(&blocked, b"blocks directory creation").unwrap();
    let mut service = LeagueNotices::new("1.0.1-beta.3", None);
    service.cache_path = Some(Channel::Beta.cache_path(&blocked));
    let (signer, _) = test_signer();
    let fresh = sign(&signer, sample_payload(Channel::Beta, 9));
    service
        .accept_response(Channel::Beta, NoticeResponse::Feed(fresh, None), 100)
        .unwrap();
    let current = service.snapshot(Channel::Beta).unwrap();
    assert_eq!(current.revision, 9);
    assert_eq!(current.notices.len(), 1);
    assert!(!current.cache_saved);
    let old = sign(&signer, sample_payload(Channel::Beta, 8));
    assert_eq!(
        service.accept_response(Channel::Beta, NoticeResponse::Feed(old, None), 200),
        Err(ROLLBACK),
    );
    assert_eq!(service.snapshot(Channel::Beta).unwrap().checked_at, 100);
}

#[test]
fn ipc_requires_main_window_and_no_arguments() {
    let service = LeagueNotices::new("1.0.1-beta.3", None);
    tauri::async_runtime::block_on(async {
        let snapshot = service.call("main", "cached", &[]).await.unwrap();
        assert_eq!(
            serde_json::to_value(snapshot).unwrap(),
            json!({ "channel": "beta", "revision": 0, "notices": [], "checkedAt": 0, "cacheSaved": true }),
        );
        assert!(service.call("opgg", "cached", &[]).await.is_err());
        assert!(service.call("aux", "refresh", &[]).await.is_err());
        assert!(service
            .call("main", "refresh", &[json!("stable")])
            .await
            .is_err());
        assert!(service.call("main", "get", &[]).await.is_err());
    });
}

#[test]
#[ignore = "requires publisher fixtures at HKSLGT_NOTICE_TEST_DIR"]
fn publisher_fixtures_verify_in_rust() {
    let directory = std::env::var_os("HKSLGT_NOTICE_TEST_DIR")
        .expect("set HKSLGT_NOTICE_TEST_DIR to the publisher fixture directory");
    for (channel, wrong_channel) in [
        (Channel::Beta, Channel::Stable),
        (Channel::Stable, Channel::Beta),
    ] {
        let path = channel.cache_path(Path::new(&directory));
        let bytes = read_limited(&path, BODY_LIMIT).unwrap();
        assert!(
            Envelope::parse(&bytes, channel, PUBLIC_KEY).is_ok(),
            "{}",
            path.display()
        );
        assert_eq!(
            Envelope::parse(&bytes, wrong_channel, PUBLIC_KEY).unwrap_err(),
            INVALID_CHANNEL
        );
    }
}

#[test]
#[ignore = "makes public GitHub requests only with HKSLGT_NOTICE_LIVE=1"]
fn hosted_feeds_verify_in_rust_when_enabled() {
    if std::env::var("HKSLGT_NOTICE_LIVE").as_deref() != Ok("1") {
        eprintln!("Hosted notice check skipped. Set HKSLGT_NOTICE_LIVE=1 to enable it.");
        return;
    }

    tauri::async_runtime::block_on(async {
        for channel in [Channel::Stable, Channel::Beta] {
            let NoticeResponse::Feed(envelope, etag) = fetch(channel, None)
                .await
                .unwrap_or_else(|error| panic!("Could not verify {}: {error}", channel.url()))
            else {
                panic!("Unexpected 304 from {} without a validator", channel.url());
            };
            if let Some(etag) = etag {
                let response = fetch(channel, Some(&etag)).await.unwrap_or_else(|error| {
                    panic!("Could not revalidate {}: {error}", channel.url())
                });
                if let NoticeResponse::Feed(revalidated, _) = response {
                    assert_eq!(
                        revalidated.payload,
                        envelope.payload,
                        "The signed payload from {} changed during verification",
                        channel.url(),
                    );
                }
            }
        }
    });
}
