use super::*;

pub(super) fn check(
    alice: &Session,
    bob: &Session,
    id: &str,
    receive: fn(&Session, &str, &str) -> Post,
    wait: fn(&Session),
) {
    let title = "Когда встречаемся?";
    alice
        .create_poll(
            id.into(),
            title.into(),
            vec!["Завтра".into(), "В пятницу".into()],
            false,
        )
        .unwrap();
    let post = receive(bob, id, title);
    let poll = post.poll.unwrap();
    assert_eq!(poll.choices.len(), 2);
    assert!(!poll.closed);
    let vote = |choice: &str| bob.vote_poll(id.into(), post.id.clone(), choice.into());
    assert!(vote("unknown").is_err());
    assert!(bob.end_poll(id.into(), post.id.clone()).is_err());
    vote(&poll.choices[1].id).unwrap();
    let check = |s: &Session, closed: bool, mine: bool| {
        for _ in 0..10 {
            let Some(item) = s
                .history(id.into())
                .unwrap()
                .into_iter()
                .find(|p| p.id == post.id)
            else {
                wait(s);
                continue;
            };
            let state = item.poll.unwrap();
            if state.closed == closed
                && state.choices[1].votes == 1
                && state.choices[1].selected == mine
            {
                return;
            }
            wait(s);
        }
        panic!("poll state did not converge");
    };
    check(alice, false, false);
    alice.end_poll(id.into(), post.id.clone()).unwrap();
    check(bob, true, true);
    assert!(vote(&poll.choices[0].id).is_err());
}
