//! The AI model saved in the settings is the one that is asked. Only a fake server on the
//! loopback address, no real settings file.

use std::io::{Read, Write};
use std::net::TcpListener;

use zalo_rust::app_core::model::group_workspace::summarize_with;
use zalo_rust::group_llm::{GroupContext, GroupRecentMessage};
use zalo_rust::llm::{resolve_endpoint, UnifiedProvider};

/// One test, as it clears environment variables of the whole process.
#[test]
fn saved_settings_choose_the_endpoint_below_the_environment() {
    for name in ["CTDOZ_BASE_URL", "CTDOZ_MODEL", "CTDOZ_API_KEY"] {
        std::env::remove_var(name);
    }
    let json = r#"{"llm_base_url":"https://ai.example/v1/","llm_api_key":"k","llm_model":"m1","other":1}"#;
    let ep = UnifiedProvider::from_saved_json(json).ep;
    assert_eq!((ep.base_url.as_str(), ep.model.as_str()), ("https://ai.example/v1", "m1"));
    // macOS looks into the keychain of the machine first.
    if cfg!(not(target_os = "macos")) {
        assert_eq!(ep.api_key, "k");
    }

    std::env::set_var("CTDOZ_MODEL", "m2");
    assert_eq!(UnifiedProvider::from_saved_json(json).ep.model, "m2");
    std::env::remove_var("CTDOZ_MODEL");

    // Nothing saved still finds one of the fallbacks.
    for unset in ["", "{}", "not json"] {
        assert!(!UnifiedProvider::from_saved_json(unset).ep.is_stub(), "{unset:?}");
    }
}

#[test]
fn an_address_without_a_model_never_falls_through_to_another_endpoint() {
    let ep = resolve_endpoint(("https://ai.example/v1", "secret", ""));
    assert_eq!(ep.base_url, "https://ai.example/v1");
    assert!(ep.is_stub());
}

#[test]
fn the_prompt_has_the_messages_oldest_first() {
    let said = |n: usize| GroupRecentMessage { sender: "An".into(), text: format!("tin-{n:02}"), time: String::new() };
    let context = GroupContext { recent_messages: (0..30).map(said).collect(), ..GroupContext::default() };
    let provider = UnifiedProvider::from_parts("https://ai.example/v1", "", "m", "manual");
    let (_, prompt) = provider.sys_and_user(&context, None);
    let places: Vec<_> = (0..30).map(|n| prompt.find(&format!("tin-{n:02}")).unwrap()).collect();
    assert!(places.is_sorted());
}

#[test]
fn a_summary_comes_from_the_server_and_a_missing_one_is_told_plainly() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/v1", server.local_addr().unwrap());
    let served = std::thread::spawn(move || {
        let (mut stream, _) = server.accept().unwrap();
        let (mut asked, mut part) = (Vec::new(), [0u8; 4096]);
        while !String::from_utf8_lossy(&asked).contains("Chốt giá") {
            let read = stream.read(&mut part).unwrap();
            assert!(read > 0, "the request ended without the message");
            asked.extend_from_slice(&part[..read]);
        }
        let body = r#"{"choices":[{"message":{"content":"Đã chốt giá"}}]}"#;
        let head = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close";
        write!(stream, "{head}\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        String::from_utf8_lossy(&asked).into_owned()
    });
    let said = GroupRecentMessage { sender: "An".into(), text: "Chốt giá".into(), time: String::new() };
    let context = GroupContext { recent_messages: vec![said], ..GroupContext::default() };
    let provider = UnifiedProvider::from_parts(&address, "k1", "m1", "manual");
    assert_eq!(summarize_with(&provider, &context), Ok("Đã chốt giá".to_owned()));
    let asked = served.join().unwrap();
    assert!(asked.starts_with("POST /v1/chat/completions"));
    assert!(asked.to_lowercase().contains("authorization: bearer k1"));
    assert!(asked.contains(r#""model":"m1""#));

    let gone = summarize_with(&provider, &context).unwrap_err();
    assert!(gone.starts_with("Không kết nối được"), "{gone}");
}
