use douyin_brige::{Bridge, LoginState};

#[tokio::test]
#[ignore = "手动检查发码、即时状态和定时轮询，不展示或保存二维码"]
async fn anonymous_qr_request() -> Result<(), Box<dyn std::error::Error>> {
    let mut bridge = Bridge::new()?;
    let mut login = bridge.begin_login().await?;
    let image = image::load_from_memory_with_format(login.png(), image::ImageFormat::Png)?;
    assert_eq!(image.width(), image.height());
    assert!(image.width() >= 21);
    let pixels = image.to_luma8();
    assert!(pixels.iter().any(|&value| value < 64) && pixels.iter().any(|&value| value > 192));
    eprintln!(
        "二维码图片为 {} 像素，首次查询已确认待扫码，等待下一次轮询",
        image.width()
    );
    tokio::time::sleep(login.poll_interval()).await;
    assert!(matches!(login.poll().await?, LoginState::Waiting));
    assert!(bridge.saved_session().is_err());
    Ok(())
}
