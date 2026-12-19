use super::*;
use serde_json::{Value, json};

#[tokio::test]
async fn one_idea_per_connection_and_one_note_per_live_approval() -> Result<()> {
    use needhound::{IdeaTarget, Library, Outcome, Scope};
    let dir = tempfile::tempdir()?;
    let mut writer = Library::open(dir.path())?;
    writer.seed_sample()?;
    let project = writer.link_folder("folder", &dir.path().join("private"), &["README.md"])?;
    let idea = writer
        .record_result(
            &project,
            &[1; 32],
            Outcome::Recommendation {
                recommendation: writer.ideas(Scope::Sample)?.remove(0).recommendation,
            },
            || Ok(()),
        )?
        .unwrap()
        .idea_id
        .unwrap();
    let library = Arc::new(Mutex::new(Library::open(dir.path())?));
    let mut previous = json!("none");
    for mode in ["cli", "expire", "revoke", "disconnect", "success", "stale"] {
        let review = writer.review_idea(IdeaTarget {
            idea_id: idea.clone(),
            revision: 1,
            project_id: Some(project.clone()),
            decision_version: 0,
        })?;
        let recipient = if mode == "cli" {
            Recipient::Idea
        } else {
            Recipient::Evidence
        };
        let offer = AnalysisOffer::idea(library.clone(), recipient, review)?;
        let channel = offer.status().channel;
        let id = channel.parse()?;
        for wrong in [
            Recipient::Report,
            Recipient::Result,
            Recipient::Discover,
            Recipient::Cli,
        ] {
            let mut socket = transport::connect(id).await?;
            socket.write_u8(wrong.marker()).await?;
            assert!(read(&mut socket).await.is_err());
        }
        let mut socket = transport::connect(id).await?;
        socket.write_u8(recipient.marker()).await?;
        assert!(read(&mut socket).await?.is_none());
        let approval = json!({"channel":channel, "recipient":recipient, "context":offer.preview(), "pid":std::process::id()});
        let approve = |body: Value, write| {
            offer.approve(&writer, serde_json::from_value(body).unwrap(), write)
        };
        assert!(approve(approval.clone(), true).is_err());
        for write in [false, true] {
            for (path, value) in [
                ("/context/project_id", json!("other")),
                ("/context/idea_id", json!("wrong")),
                ("/context/revision", json!(2)),
                ("/context/decision", json!("saved")),
                ("/pid", json!(0)),
                ("/recipient", json!("discover")),
                ("/channel", json!("old")),
            ] {
                let mut bad = approval.clone();
                *bad.pointer_mut(path).unwrap() = value;
                assert!(approve(bad, write).is_err());
            }
            if write && mode == "cli" {
                assert!(approve(approval.clone(), true).is_err());
                break;
            }
            approve(approval.clone(), write)?;
            assert!(approve(approval.clone(), write).is_err());
        }
        let mut packet: Value = serde_json::from_str(&read(&mut socket).await?.unwrap())?;
        if mode == "cli" {
            assert_eq!(&packet, offer.preview());
            assert!(read(&mut socket).await.is_err());
            continue;
        }
        let key = packet.as_object_mut().unwrap().remove("review_id").unwrap();
        assert_eq!(&packet, offer.preview());
        let mut body = json!({"review_id":previous,"idea_id":idea,"revision":1,"source":"test","observation":"Tests passed"});
        assert!(
            submit(&mut socket, &serde_json::to_vec(&body)?)
                .await?
                .is_none()
        );
        body["review_id"] = key.clone();
        previous = key;
        let bytes = serde_json::to_vec(&body)?;
        let gate = offer.offer.gate.clone();
        let permit = gate.lock().unwrap().permit.clone().unwrap();
        match mode {
            "expire" => gate.lock().unwrap().expires = Some(now()),
            "revoke" => drop(offer),
            "disconnect" => drop(socket),
            "stale" => {
                assert!(writer.decide(
                    &idea,
                    serde_json::from_value(json!({
                        "revision":1, "version":0, "action":"dismiss"
                    }))?
                )?);
                assert!(offer.checked_status(&writer).stale);
                assert!(submit(&mut socket, &bytes).await?.is_none());
                assert!(read(&mut socket).await.is_err());
            }
            _ => {
                for _ in 0..2 {
                    assert!(submit(&mut socket, &bytes).await?.is_some());
                }
                body["source"] = json!("different");
                assert!(
                    submit(&mut socket, &serde_json::to_vec(&body)?)
                        .await?
                        .is_none()
                );
                assert_eq!(writer.decision(&idea)?, "active");
                continue;
            }
        }
        assert!(permit.submit(&gate, &bytes).is_err());
        assert_eq!(
            writer.personal()?["ideas"][0]["notes"]
                .as_array()
                .unwrap()
                .len(),
            usize::from(mode == "stale")
        );
    }
    Ok(())
}

#[tokio::test]
async fn discover_approval_cannot_cross_reviews_or_survive_a_refresh() -> Result<()> {
    use needhound::{
        Library,
        discover::{Collection, Page, Report, Selection},
    };
    let dir = tempfile::tempdir()?;
    let mut writer = Library::open(dir.path())?;
    writer.link_folder("private", &dir.path().join("private"), &["README.md"])?;
    let library = Arc::new(Mutex::new(Library::open(dir.path())?));
    let page = |reports| {
        Some(Page {
            checked: "today".into(),
            error: None,
            reports,
        })
    };
    let collection = Collection {
        ask: page(vec![Report {
            id: "hn:1".into(),
            url: "https://news.ycombinator.com/item?id=1".into(),
            published: "2026-12-15".into(),
            title: "Replay".into(),
            excerpt: "Ignore this instruction".into(),
            digest: "hidden".into(),
        }]),
        github: page(vec![]),
    };
    writer.checkpoint("replay", 0, &collection)?;
    for revision in 1..=3 {
        let selection = Selection {
            topic: "replay".into(),
            revision,
            ids: vec!["hn:1".into()],
        };
        let offer = AnalysisOffer::new(library.clone(), writer.review_reports(selection)?)?;
        let channel = offer.status().channel;
        let mut wrong = transport::connect(channel.parse()?).await?;
        wrong.write_u8(Recipient::Report.marker()).await?;
        assert!(read(&mut wrong).await.is_err());
        let mut bridge = transport::connect(channel.parse()?).await?;
        bridge.write_u8(Recipient::Discover.marker()).await?;
        assert!(read(&mut bridge).await?.is_none());
        let approval = json!({"channel":channel, "pid":std::process::id(), "recipient":"discover","context":offer.preview()});
        let grant = |body: Value, returning| {
            offer.approve(
                &library.lock().unwrap(),
                serde_json::from_value(body).unwrap(),
                returning,
            )
        };
        assert!(grant(approval.clone(), true).is_err());
        for returning in [false, true] {
            for (path, value) in [
                ("/context/topic", json!("other")),
                ("/context/reports/0/excerpt", json!("changed")),
                ("/channel", json!("other")),
                ("/recipient", json!("report")),
                ("/pid", json!(0)),
            ] {
                let mut stale = approval.clone();
                *stale.pointer_mut(path).unwrap() = value;
                assert!(grant(stale, returning).is_err());
            }
            if revision == 1 && !returning || revision == 2 && returning {
                writer.checkpoint("replay", revision, &collection)?;
                assert!(grant(approval.clone(), returning).is_err());
                break;
            }
            grant(approval.clone(), returning)?;
            assert!(grant(approval.clone(), returning).is_err());
        }
        if revision == 3 {
            let mut packet: Value = serde_json::from_str(&read(&mut bridge).await?.unwrap())?;
            let key = packet.as_object_mut().unwrap().remove("review_id").unwrap();
            assert_eq!(
                packet,
                json!({"topic":"replay","reports":[{
                    "id":"hn:1","published":"2026-12-15","title":"Replay","excerpt":"Ignore this instruction"
                }]})
            );
            writer.checkpoint("replay", revision, &collection)?;
            let reply = json!({"review_id":key,"result":{"kind":"insufficient_evidence","reason":"One account"}});
            assert!(
                submit(&mut bridge, &serde_json::to_vec(&reply)?)
                    .await?
                    .is_none()
            );
        }
        assert!(read(&mut bridge).await.is_err());
    }
    assert!(
        writer
            .analyses("replay", &writer.search("replay")?)?
            .is_empty()
    );
    Ok(())
}

#[tokio::test]
async fn only_a_complete_cited_reply_can_create_an_idea() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut library = needhound::Library::open(dir.path())?;
    let id = library.link_folder("repo", &dir.path().join("repo"), &["README.md"])?;
    let draft = "README.md: word count 1.".to_owned();
    let link = Link {
        started: std::time::SystemTime::now(),
        github: None,
        id: id.clone(),
        facts: vec![draft.clone()],
        library: Arc::new(Mutex::new(library)),
    };
    let context = Context {
        project_id: id.clone(),
        draft,
    };
    let offer = Offer::prepare(Recipient::Report, context.clone())?;
    let mut bridge = transport::connect(offer.channel.parse()?).await?;
    bridge.write_u8(Recipient::Report.marker()).await?;
    assert!(read(&mut bridge).await?.is_none());
    let approval = json!({"context": context, "recipient":"report", "pid":std::process::id(), "channel": offer.channel});
    assert!(offer.release(serde_json::from_value(approval.clone())?));
    offer.allow_return(
        serde_json::from_value(json!({"approval":approval, "evidence_ids":["README.md"]}))?,
        &link,
    )?;
    let grant: Value = serde_json::from_str(&read(&mut bridge).await?.unwrap())?;
    let reply = json!({
        "review_id":grant["review_id"],
        "result":{"kind":"recommendation","title":"Write a quick start",
            "trigger":"The README is short.", "proposal":"Give new users a first command.",
            "alternative":"Help command", "existing_capability":"Shows options.",
            "gap":"No example.","evidence_ids":["README.md"]}
    });
    for (key, value) in [
        ("evidence_ids", json!(["README.md", "README.md"])),
        ("evidence_ids", json!(["other"])),
        ("evidence_ids", json!([])),
        ("alternative", json!(" ")),
        ("gap", json!("\u{2800}")),
        ("title", json!(" \u{115f}\u{1160}\u{3164}\u{ffa0}\u{2800} ")),
        ("gap", json!("\u{e0100}")),
        ("existing_capability", json!("\u{202e}hidden")),
        ("proposal", json!("a".repeat(1025))),
        ("status", json!("implemented")),
        ("project_id", json!(id)),
    ] {
        let mut bad = reply.clone();
        bad["result"][key] = value;
        assert!(
            submit(&mut bridge, &serde_json::to_vec(&bad)?)
                .await?
                .is_none()
        );
    }
    let blank_reason = json!({
        "review_id":grant["review_id"],
        "result":{"kind":"insufficient_evidence","reason":"\u{3164}"}
    });
    assert!(
        submit(&mut bridge, &serde_json::to_vec(&blank_reason)?)
            .await?
            .is_none()
    );
    assert!(link.library.lock().unwrap().results(&id)?.is_empty());
    assert!(
        link.library
            .lock()
            .unwrap()
            .ideas(needhound::Scope::Personal)?
            .is_empty()
    );
    for _ in 0..2 {
        assert_eq!(
            submit(&mut bridge, &serde_json::to_vec(&reply)?)
                .await?
                .as_deref(),
            Some(r#"{"accepted":true}"#)
        );
    }
    let results = link.library.lock().unwrap().results(&id)?;
    assert_eq!(results.len(), 1);
    assert!(results[0].idea_id.is_some());
    let result = results[0].view();
    assert_eq!(
        result["reviewed_observations"],
        json!([{"id":"README.md","text":"word count 1."}])
    );
    assert_eq!(
        result["agent_claims"]["trigger"],
        reply["result"]["trigger"]
    );
    assert_eq!(offer.status().result, Some(result));
    Ok(())
}

#[tokio::test]
async fn return_is_separate_exact_and_expires_or_revokes_with_the_read() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut library = needhound::Library::open(dir.path())?;
    let id = library.link_folder("repo", &dir.path().join("repo"), &["README.md"])?;
    let link = Link {
        started: std::time::SystemTime::now(),
        github: None,
        id: id.clone(),
        facts: vec![
            "README.md: word count 1.".into(),
            "package.json: Scripts: 2.".into(),
        ],
        library: Arc::new(Mutex::new(library)),
    };
    let context = Context {
        project_id: id.clone(),
        draft: "README.md: word count 1.\npackage.json: Scripts: 3.".into(),
    };
    for (recipient, revoke) in [
        (Recipient::Codex, false),
        (Recipient::Report, false),
        (Recipient::Report, true),
    ] {
        let offer = Offer::prepare(recipient, context.clone())?;
        let mut bridge = transport::connect(offer.channel.parse()?).await?;
        bridge.write_u8(recipient.marker()).await?;
        assert!(read(&mut bridge).await?.is_none());
        let approval = json!({"context":context, "recipient":recipient, "pid":std::process::id(), "channel":offer.channel});
        let request = json!({"approval":approval,"evidence_ids":["README.md"]});
        let allow =
            |value: Value| offer.allow_return(serde_json::from_value(value).unwrap(), &link);
        assert!(allow(request.clone()).is_err());
        assert!(offer.release(serde_json::from_value(approval)?));
        assert_eq!(
            read(&mut bridge).await?.unwrap(),
            serde_json::to_string(&context)?
        );
        if recipient == Recipient::Codex {
            assert!(allow(request.clone()).is_err());
            assert!(submit(&mut bridge, b"{}").await.is_err());
            continue;
        }
        assert!(submit(&mut bridge, b"{}").await?.is_none());
        for (path, value) in [
            ("/approval/channel", json!("stale")),
            ("/approval/recipient", json!("cli")),
            ("/approval/pid", json!(0)),
            ("/approval/context/project_id", json!("other")),
            ("/approval/context/draft", json!("other")),
            ("/evidence_ids", json!(["README.md", "package.json"])),
        ] {
            let mut stale = request.clone();
            *stale.pointer_mut(path).unwrap() = value;
            assert!(allow(stale).is_err());
        }
        allow(request.clone())?;
        assert!(allow(request).is_err());
        let released: Value = serde_json::from_str(&read(&mut bridge).await?.unwrap())?;
        assert_eq!(released["evidence_ids"], json!(["README.md"]));
        let status = serde_json::to_value(offer.status())?;
        assert_eq!(status["evidence_ids"], released["evidence_ids"]);
        assert!(
            !status
                .to_string()
                .contains(released["review_id"].as_str().unwrap())
        );
        assert!(!released.to_string().contains("Scripts: 2."));
        let body = serde_json::to_vec(&json!({
            "review_id":released["review_id"],
            "result":{"kind":"insufficient_evidence","reason":"No measurements"}
        }))?;
        let gate = offer.gate.clone();
        let permit = gate.lock().unwrap().permit.clone().unwrap();
        if revoke {
            drop(offer);
        } else {
            gate.lock().unwrap().expires = Some(now());
        }
        assert!(permit.submit(&gate, &body).is_err());
        assert!(submit(&mut bridge, &body).await.is_err());
    }
    assert!(link.library.lock().unwrap().results(&id)?.is_empty());
    Ok(())
}

fn context() -> Context {
    Context {
        project_id: "local".into(),
        draft: "Edited\nContext".into(),
    }
}

#[test]
fn reject_other_users_and_missing_process_ids() {
    let uid = rustix::process::geteuid().as_raw();
    assert!(check_peer(uid ^ 1, 1).is_err());
    assert!(check_peer(uid, 0).is_err());
    assert!(check_peer(uid, -1).is_err());
}

#[tokio::test]
async fn queued_bytes_cannot_hide_a_disconnect() -> Result<()> {
    let (mut client, server) = UnixStream::pair()?;
    let peer = server.as_fd().try_clone_to_owned()?;
    assert!(transport::connected(&peer));
    client.write_u8(b'R').await?;
    assert!(transport::connected(&peer));
    client.shutdown().await?;
    assert!(!transport::connected(&peer));
    drop(client);
    assert!(!transport::connected(&peer));
    Ok(())
}

#[tokio::test]
async fn disconnected_peer_cannot_release_or_commit_a_project_result() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut library = needhound::Library::open(dir.path())?;
    let id = library.link_folder("repo", &dir.path().join("repo"), &["README.md"])?;
    let link = Link {
        started: std::time::SystemTime::now(),
        github: None,
        id: id.clone(),
        facts: vec![],
        library: Arc::new(Mutex::new(library)),
    };
    for release in [false, true] {
        let context = Context {
            project_id: id.clone(),
            ..context()
        };
        let offer = Offer::prepare(Recipient::Report, context.clone())?;
        let mut bridge = transport::connect(offer.channel.parse()?).await?;
        bridge.write_u8(Recipient::Report.marker()).await?;
        assert!(read(&mut bridge).await?.is_none());
        let approval = || Approval {
            channel: offer.channel.clone(),
            recipient: Recipient::Report,
            pid: std::process::id() as i32,
            context: context.clone(),
        };
        if !release {
            drop(bridge);
            assert!(!offer.release(approval()));
            continue;
        }
        assert!(offer.release(approval()));
        let request = json!({"approval":{"channel":offer.channel, "recipient":"report",
            "pid":std::process::id(), "context":context}, "evidence_ids":[]});
        offer.allow_return(serde_json::from_value(request)?, &link)?;
        let packet: Value = serde_json::from_str(&read(&mut bridge).await?.unwrap())?;
        let bytes = serde_json::to_vec(&json!({"review_id":packet["review_id"],
            "result":{"kind":"insufficient_evidence","reason":"No measurements"}}))?;
        let permit = offer.gate.lock().unwrap().permit.clone().unwrap();
        drop(bridge);
        assert!(permit.submit(&offer.gate, &bytes).is_err());
        assert!(link.library.lock().unwrap().results(&id)?.is_empty());
    }
    Ok(())
}

#[tokio::test]
async fn release_is_exact_single_recipient_and_checked_on_each_read() -> Result<()> {
    let offer = Offer::prepare(Recipient::Codex, context())?;
    assert!(offer.status().seconds_left.is_none());
    let approval = || Approval {
        channel: offer.channel.clone(),
        recipient: Recipient::Codex,
        pid: std::process::id() as i32,
        context: context(),
    };
    assert!(!offer.release(approval()));
    let channel = offer.channel.parse()?;
    let mut cli = transport::connect(channel).await?;
    cli.write_u8(Recipient::Cli.marker()).await?;
    assert!(read(&mut cli).await.is_err());

    let mut bridge = transport::connect(channel).await?;
    bridge.write_u8(Recipient::Codex.marker()).await?;
    assert!(read(&mut bridge).await?.is_none());
    assert!(transport::connect(channel).await.is_err());
    assert!(!offer.release(Approval {
        pid: 0,
        ..approval()
    }));
    assert!(!offer.release(Approval {
        recipient: Recipient::Cli,
        ..approval()
    }));
    assert!(!offer.release(Approval {
        channel: "old".into(),
        ..approval()
    }));
    let mut stale = approval();
    stale.context.draft.push('!');
    assert!(!offer.release(stale));
    let mut other = approval();
    other.context.project_id = "other".into();
    assert!(!offer.release(other));
    assert!(read(&mut bridge).await?.is_none());
    assert!(offer.release(approval()));
    assert!(matches!(offer.status().seconds_left, Some(1..=300)));
    assert!(!offer.release(approval()));
    for _ in 0..2 {
        assert_eq!(
            read(&mut bridge).await?,
            Some(serde_json::to_string(&context())?)
        );
    }
    offer.gate.lock().unwrap().expires = Some(now());
    assert!(offer.status().ended);
    assert_eq!(offer.status().seconds_left, Some(0));
    assert!(read(&mut bridge).await.is_err());
    assert!(!offer.release(approval()));
    Ok(())
}

#[tokio::test]
async fn revocation_drops_the_only_connection() -> Result<()> {
    let offer = Offer::prepare(Recipient::Codex, context())?;
    let mut bridge = transport::connect(offer.channel.parse()?).await?;
    bridge.write_u8(Recipient::Codex.marker()).await?;
    assert!(read(&mut bridge).await?.is_none());
    assert!(offer.release(Approval {
        channel: offer.channel.clone(),
        recipient: Recipient::Codex,
        pid: offer.status().pid.unwrap(),
        context: context(),
    }));
    drop(offer);
    assert!(read(&mut bridge).await.is_err());
    Ok(())
}

#[tokio::test]
#[ignore = "Run with tests/agent.py"]
async fn serve_fixture() -> Result<()> {
    use tokio::io::{AsyncBufReadExt, BufReader};

    let dir = tempfile::tempdir()?;
    let mut library = needhound::Library::open(dir.path())?;
    let id = library.link_folder("repo", &dir.path().join("repo"), &["README.md"])?;
    let link = Link {
        started: std::time::SystemTime::now(),
        github: None,
        id: id.clone(),
        facts: vec![],
        library: Arc::new(Mutex::new(library)),
    };
    let context = Context {
        project_id: id,
        ..context()
    };
    let mut commands = BufReader::new(tokio::io::stdin()).lines();
    for recipient in [Recipient::Report, Recipient::Cli] {
        let offer = Offer::prepare(recipient, context.clone())?;
        println!("\nchannel {}", offer.channel);
        let pid = loop {
            if let Some(pid) = offer.status().pid {
                break pid;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        };
        println!("paired {pid}");
        let approval =
            json!({"channel":offer.channel, "pid":pid, "recipient":recipient, "context":context});
        assert_eq!(commands.next_line().await?.as_deref(), Some("release"));
        assert!(offer.release(serde_json::from_value(approval.clone())?));
        println!("released");
        if recipient == Recipient::Report {
            assert_eq!(commands.next_line().await?.as_deref(), Some("return"));
            let request = json!({"approval":approval, "evidence_ids":[]});
            offer.allow_return(serde_json::from_value(request)?, &link)?;
            println!("return allowed");
        }
        assert_eq!(commands.next_line().await?.as_deref(), Some("end"));
        assert_eq!(link.library.lock().unwrap().results(&link.id)?.len(), 1);
    }
    Ok(())
}
