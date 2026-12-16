use super::*;

fn context() -> Context {
    Context {
        project_id: "local".into(),
        draft: "Edited\nContext".into(),
    }
}

#[tokio::test]
async fn release_is_exact_single_recipient_and_checked_on_each_read() -> Result<()> {
    let offer = Offer::prepare(Recipient::Codex, context())?;
    let approval = || Approval {
        channel: offer.channel.clone(),
        recipient: Recipient::Codex,
        pid: std::process::id() as i32,
        context: context(),
    };
    assert!(!offer.release(approval()));
    let addr = address(offer.channel.parse()?);
    let mut cli = UnixStream::connect(&addr).await?;
    cli.write_u8(Recipient::Cli.marker()).await?;
    assert!(read(&mut cli).await.is_err());

    let mut bridge = UnixStream::connect(&addr).await?;
    bridge.write_u8(Recipient::Codex.marker()).await?;
    assert!(read(&mut bridge).await?.is_none());
    assert!(UnixStream::connect(&addr).await.is_err());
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
    assert!(!offer.release(approval()));
    for _ in 0..2 {
        assert_eq!(
            read(&mut bridge).await?,
            Some(serde_json::to_string(&context())?)
        );
    }
    offer.gate.lock().unwrap().expires = Some(now());
    assert!(offer.status().ended);
    assert!(read(&mut bridge).await.is_err());
    assert!(!offer.release(approval()));
    Ok(())
}

#[tokio::test]
async fn revocation_drops_the_only_connection() -> Result<()> {
    let offer = Offer::prepare(Recipient::Codex, context())?;
    let mut bridge = UnixStream::connect(address(offer.channel.parse()?)).await?;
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
