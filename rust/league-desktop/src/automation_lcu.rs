//! The only additional LCU endpoints available to native automation. No renderer URL or payload.
use super::*;

pub(crate) enum AutomationRead {
    Presence,
    Friends,
    Invitations,
    Conversations,
}

pub(crate) enum AutomationWrite<'a> {
    Reconnect,
    Promote(u64),
    Invite(u64),
    Respond(&'a str, bool),
    Message {
        conversation: &'a str,
        body: &'a str,
        local: bool,
    },
}

fn segment(id: &str) -> Result<&str, LcuError> {
    if id.is_empty()
        || id.len() > 512
        || matches!(id, "." | "..")
        || id.chars().any(|c| {
            c.is_control() || c.is_whitespace() || matches!(c, '/' | '\\' | '?' | '#' | '%')
        })
    {
        return Err(LcuError::InvalidPayload);
    }
    Ok(id)
}

impl LcuTransport {
    pub(crate) async fn automation_read(
        &self,
        target: &LcuTarget<'_>,
        read: AutomationRead,
    ) -> Result<Option<Value>, LcuError> {
        let (path, limit) = match read {
            AutomationRead::Presence => ("/lol-chat/v1/me", 64 * 1024),
            AutomationRead::Friends => ("/lol-chat/v1/friends", 4 * 1024 * 1024),
            AutomationRead::Invitations => ("/lol-lobby/v2/received-invitations", 512 * 1024),
            AutomationRead::Conversations => ("/lol-chat/v1/conversations", 2 * 1024 * 1024),
        };
        Self::read_json(
            self.local_json_get(target, path)
                .timeout(Duration::from_secs(2)),
            limit,
        )
        .await
    }

    fn automation_request(
        &self,
        target: &LcuTarget<'_>,
        action: AutomationWrite<'_>,
    ) -> Result<RequestBuilder, LcuError> {
        use AutomationWrite::*;
        let (path, data) = match action {
            Reconnect => ("/lol-gameflow/v1/reconnect".to_owned(), None),
            Promote(id) if id > 0 => (format!("/lol-lobby/v2/lobby/members/{id}/promote"), None),
            Invite(id) if id > 0 => (
                "/lol-lobby/v2/lobby/invitations".to_owned(),
                Some(json!([{"toSummonerId":id}])),
            ),
            Respond(id, accept) => (
                format!(
                    "/lol-lobby/v2/received-invitations/{}/{}",
                    segment(id)?,
                    if accept { "accept" } else { "decline" }
                ),
                None,
            ),
            Message {
                conversation,
                body,
                local,
            } if !body.trim().is_empty() && body.len() <= 4096 => (
                format!(
                    "/lol-chat/v1/conversations/{}/messages",
                    segment(conversation)?
                ),
                Some(
                    json!({"body":body,"fromPid":"","fromSummonerId":0,"id":conversation,
                    "isHistorical":false,"timestamp":"","type":if local {"celebration"} else {"chat"}}),
                ),
            ),
            _ => return Err(LcuError::InvalidPayload),
        };
        let request = self
            .client
            .post(format!("https://127.0.0.1:{}{path}", target.port))
            .basic_auth("riot", Some(target.token))
            .timeout(Duration::from_secs(2));
        Ok(match data {
            Some(payload) => request
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(payload.to_string()),
            None => request,
        })
    }

    pub(crate) async fn automate(
        &self,
        target: &LcuTarget<'_>,
        action: AutomationWrite<'_>,
    ) -> Result<(), LcuError> {
        self.send_action(self.automation_request(target, action)?)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn closed_routes_use_native_ids_only_and_keep_messages_local_by_default() {
        let client = LcuTransport::new().unwrap();
        let target = LcuTarget::new(35000, "local-fixture-only").unwrap();
        let request = |action| {
            client
                .automation_request(&target, action)
                .unwrap()
                .build()
                .unwrap()
        };
        for id in [
            "",
            ".",
            "..",
            "abc/def",
            "foo?channel",
            "%2e%2e",
            "a\\b",
            "foo#bar",
        ] {
            assert!(client
                .automation_request(&target, AutomationWrite::Respond(id, false))
                .is_err());
        }
        for (action, path) in [
            (AutomationWrite::Reconnect, "/lol-gameflow/v1/reconnect"),
            (
                AutomationWrite::Promote(9),
                "/lol-lobby/v2/lobby/members/9/promote",
            ),
            (
                AutomationWrite::Respond("abc-1", true),
                "/lol-lobby/v2/received-invitations/abc-1/accept",
            ),
            (
                AutomationWrite::Respond("abc-1", false),
                "/lol-lobby/v2/received-invitations/abc-1/decline",
            ),
        ] {
            let r = request(action);
            assert_eq!(r.url().as_str(), format!("https://127.0.0.1:35000{path}"));
            assert_eq!(r.method(), reqwest::Method::POST);
        }
        let body = |r: reqwest::Request| {
            serde_json::from_slice::<Value>(r.body().unwrap().as_bytes().unwrap()).unwrap()
        };
        assert_eq!(
            body(request(AutomationWrite::Invite(88))),
            json!([{"toSummonerId":88}])
        );
        for (local, kind) in [(true, "celebration"), (false, "chat")] {
            let r = request(AutomationWrite::Message {
                conversation: "room@fixture",
                body: "蓝色方",
                local,
            });
            assert_eq!(
                r.url().path(),
                "/lol-chat/v1/conversations/room@fixture/messages"
            );
            let payload = body(r);
            assert_eq!(payload["body"], "蓝色方");
            assert_eq!(payload["type"], kind);
        }
    }
}
