use genet_wire::network::NetworkChoice;

use super::*;

fn go_offline(server: &Server, offline: bool) {
    server.network.choose(NetworkChoice {
        offline,
        ..NetworkChoice::default()
    });
}

#[tokio::test]
async fn what_was_kept_is_shown_whatever_its_age() {
    let strict = [("cache-control", "max-age=0, must-revalidate")];
    let server = Server::with([reply(200, &strict, b"one")]);
    let cx = browser(&server);
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, new("one"));
    go_offline(&server, true);
    for mode in [
        CacheMode::Default,
        CacheMode::NoCache,
        CacheMode::ForceCache,
    ] {
        assert_eq!(read(&cx, with_mode(mode)).await, kept("one"), "{mode:?}");
    }
    assert_eq!(server.times(), 1);
}

#[tokio::test]
async fn what_was_never_kept_says_that_offline_mode_is_on() {
    let server = Server::with([lasting(b"one")]);
    let cx = browser(&server);
    go_offline(&server, true);
    for mode in [CacheMode::Default, CacheMode::Reload, CacheMode::NoStore] {
        let answer = fetch(with_mode(mode), &cx).await;
        assert!(answer.is_network_error());
        assert_eq!(answer.unreached, Some(WireError::Offline), "{mode:?}");
    }
    let mut form = from(NEWS, PICTURE);
    form.method = Method::Post;
    assert_eq!(fetch(form, &cx).await.unreached, Some(WireError::Offline));
    assert_eq!(server.times(), 0);
    go_offline(&server, false);
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, new("one"));
}

#[tokio::test]
async fn this_computer_is_still_asked() {
    let server = Server::with([lasting(b"here")]);
    let cx = browser(&server);
    go_offline(&server, true);
    let near = from("http://localhost:8080/", "http://127.0.0.1:8080/a.png");
    assert_eq!(read(&cx, near).await, new("here"));
}

#[tokio::test]
async fn an_answer_that_never_comes_names_its_reason() {
    let server = Server::default();
    let cx = browser(&server);
    let answer = fetch(from(NEWS, PICTURE), &cx).await;
    assert_eq!(answer.unreached, Some(WireError::Silent));
}
