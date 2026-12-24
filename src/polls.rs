use super::*;
use matrix_sdk::ruma::{
    MilliSecondsSinceUnixEpoch,
    events::poll::{
        compile_unstable_poll_results,
        start::PollKind,
        unstable_end::{SyncUnstablePollEndEvent, UnstablePollEndEventContent},
        unstable_response::{
            OriginalSyncUnstablePollResponseEvent, SyncUnstablePollResponseEvent,
            UnstablePollResponseEventContent,
        },
        unstable_start::{
            NewUnstablePollStartEventContent, SyncUnstablePollStartEvent, UnstablePollAnswer,
            UnstablePollStartContentBlock, UnstablePollStartEventContent,
        },
    },
};
use std::collections::{HashMap, HashSet};

#[derive(Clone, PartialEq, uniffi::Record)]
pub struct PollChoice {
    pub id: String,
    pub text: String,
    pub votes: u64,
    pub selected: bool,
}

#[derive(Clone, PartialEq, uniffi::Record)]
pub struct Poll {
    pub question: String,
    pub choices: Vec<PollChoice>,
    pub closed: bool,
    pub hidden: bool,
}

fn block(msg: &AnySyncMessageLikeEvent) -> Option<&UnstablePollStartContentBlock> {
    if let AnySyncMessageLikeEvent::UnstablePollStart(SyncUnstablePollStartEvent::Original(start)) =
        msg
        && let UnstablePollStartEventContent::New(content) = &start.content
    {
        return Some(&content.poll_start);
    }
    None
}

pub(super) fn start(msg: &AnySyncMessageLikeEvent) -> Option<Poll> {
    let data = block(msg)?;
    Some(Poll {
        question: data.question.text.clone(),
        closed: false,
        hidden: !matches!(data.kind, PollKind::Disclosed),
        choices: data
            .answers
            .iter()
            .map(|a| PollChoice {
                id: a.id.clone(),
                text: a.text.clone(),
                votes: 0,
                selected: false,
            })
            .collect(),
    })
}

#[derive(Default)]
struct Activity {
    votes: Vec<OriginalSyncUnstablePollResponseEvent>,
    ends: Vec<(String, MilliSecondsSinceUnixEpoch)>,
}

#[derive(Default)]
pub(super) struct Polls {
    activity: HashMap<String, Activity>,
    starts: HashMap<String, UnstablePollStartContentBlock>,
}

impl Polls {
    pub(super) fn collect(&mut self, event: &AnySyncTimelineEvent) {
        let AnySyncTimelineEvent::MessageLike(msg) = event else {
            return;
        };
        match msg {
            AnySyncMessageLikeEvent::UnstablePollResponse(
                SyncUnstablePollResponseEvent::Original(v),
            ) => {
                self.activity
                    .entry(v.content.relates_to.event_id.to_string())
                    .or_default()
                    .votes
                    .push(v.clone());
            }
            AnySyncMessageLikeEvent::UnstablePollEnd(SyncUnstablePollEndEvent::Original(end)) => {
                self.activity
                    .entry(end.content.relates_to.event_id.to_string())
                    .or_default()
                    .ends
                    .push((end.sender.to_string(), end.origin_server_ts));
            }
            _ => {
                if let Some(data) = block(msg) {
                    self.starts.insert(msg.event_id().to_string(), data.clone());
                }
            }
        }
    }

    pub(super) fn apply(&mut self, item: &mut Post, me: &UserId) {
        let Some(poll) = &mut item.poll else { return };
        let Some(data) = self.starts.remove(&item.id) else {
            return;
        };
        let Some(activity) = self.activity.remove(&item.id) else {
            return;
        };
        let end = activity
            .ends
            .into_iter()
            .filter(|(sender, _)| sender == &item.sender)
            .map(|(_, time)| time)
            .min();
        poll.closed = end.is_some();
        poll.hidden &= !poll.closed;
        let results =
            compile_unstable_poll_results(&data, activity.votes.iter().map(|v| v.data()), end);
        for answer in &mut poll.choices {
            if let Some(voters) = results.get(answer.id.as_str()) {
                answer.selected = voters.contains(me);
                if !poll.hidden {
                    answer.votes = voters.len() as u64;
                }
            }
        }
    }
}

fn create(
    question: String,
    answers: Vec<String>,
    hide_results: bool,
) -> Result<UnstablePollStartEventContent, ChatError> {
    let question = question.trim();
    if question.is_empty() || !(2..=20).contains(&answers.len()) {
        return Err(ChatError::Poll);
    }
    let mut seen = HashSet::new();
    let mut options = vec![];
    for answer in answers {
        let text = answer.trim();
        if text.is_empty() || !seen.insert(text.to_lowercase()) {
            return Err(ChatError::Poll);
        }
        options.push(UnstablePollAnswer::new(
            uuid::Uuid::new_v4().to_string(),
            text,
        ));
    }
    let mut data = UnstablePollStartContentBlock::new(
        question,
        options.try_into().map_err(|_| ChatError::Poll)?,
    );
    data.kind = if hide_results {
        PollKind::Undisclosed
    } else {
        PollKind::Disclosed
    };
    Ok(NewUnstablePollStartEventContent::plain_text(question, data).into())
}

#[uniffi::export]
impl Session {
    pub fn create_poll(
        &self,
        id: String,
        question: String,
        answers: Vec<String>,
        hide_results: bool,
    ) -> Result<(), ChatError> {
        let room = self.joined(&id)?;
        let content = create(question, answers, hide_results)?;
        self.runtime
            .block_on(room.send(content).into_future())
            .map_err(|_| ChatError::Poll)?;
        Ok(())
    }

    pub fn vote_poll(&self, id: String, event: String, choice: String) -> Result<(), ChatError> {
        self.poll_action(id, event, Some(choice))
    }

    pub fn end_poll(&self, id: String, event: String) -> Result<(), ChatError> {
        self.poll_action(id, event, None)
    }
}

impl Session {
    fn poll_action(
        &self,
        id: String,
        event: String,
        choice: Option<String>,
    ) -> Result<(), ChatError> {
        let room = self.joined(&id)?;
        let target = EventId::parse(event).map_err(|_| ChatError::Poll)?;
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        self.runtime.block_on(async {
            let (start, related) = self.cached_events(&room, &target).await?;
            let mut polls = Polls::default();
            polls.collect(&start.event);
            for e in related {
                polls.collect(&e.event);
            }
            let mut item = post(start.event, me).ok_or(ChatError::Poll)?;
            polls.apply(&mut item, me);
            let poll = item.poll.filter(|p| !p.closed).ok_or(ChatError::Poll)?;
            match choice {
                Some(answer) if poll.choices.iter().any(|a| a.id == answer) => {
                    room.send(UnstablePollResponseEventContent::new(vec![answer], target))
                        .await
                }
                None if item.mine => {
                    room.send(UnstablePollEndEventContent::new(
                        crate::tr::poll_closed(),
                        target,
                    ))
                    .await
                }
                _ => return Err(ChatError::Poll),
            }
            .map_err(|_| ChatError::Poll)?;
            Ok(())
        })
    }
}

#[test]
fn poll_requires_a_question_and_distinct_nonempty_choices() {
    for (q, choices) in [
        ("", vec!["а", "б"]),
        ("?", vec!["а"]),
        ("?", vec!["а", " А "]),
        ("?", vec!["а", " "]),
    ] {
        assert!(
            create(
                q.into(),
                choices.into_iter().map(String::from).collect(),
                false
            )
            .is_err()
        );
    }
}

#[test]
fn creator_controls_when_results_are_shown() {
    for hidden in [false, true] {
        let UnstablePollStartEventContent::New(start) =
            create("?".into(), vec!["A".into(), "B".into()], hidden).unwrap()
        else {
            panic!("expected poll start")
        };
        assert_eq!(
            matches!(start.poll_start.kind, PollKind::Undisclosed),
            hidden
        );
    }
}

#[test]
fn latest_vote_before_author_close_wins_and_forged_end_is_ignored() {
    use serde_json::json;
    let event = |kind: &str, sender: &str, ts: usize, content: serde_json::Value| {
        serde_json::from_value::<AnySyncTimelineEvent>(json!({
            "event_id":format!("$e{ts}"),"sender":sender,"origin_server_ts":ts,
            "type":format!("org.matrix.msc3381.poll.{kind}"),"content":content
        }))
        .unwrap()
    };
    let author = "@creator:localhost";
    let me = UserId::parse("@me:localhost").unwrap();
    let start = event(
        "start",
        author,
        1,
        json!({"org.matrix.msc3381.poll.start":{
            "question":{"org.matrix.msc1767.text":"?"},
            "answers":[{"id":"a","org.matrix.msc1767.text":"A"},{"id":"b","org.matrix.msc1767.text":"B"}]
        }}),
    );
    let root = EventId::parse("$e1").unwrap();
    let vote = |ts, answer: &str| {
        event(
            "response",
            me.as_str(),
            ts,
            serde_json::to_value(UnstablePollResponseEventContent::new(
                vec![answer.to_string()],
                root.clone(),
            ))
            .unwrap(),
        )
    };
    let close = |sender, ts| {
        event(
            "end",
            sender,
            ts,
            serde_json::to_value(UnstablePollEndEventContent::new("closed", root.clone())).unwrap(),
        )
    };
    for closed in [false, true] {
        let mut polls = Polls::default();
        for e in [
            vote(6, "a"),
            vote(4, "b"),
            close(me.as_str(), 3),
            vote(2, "a"),
        ] {
            polls.collect(&e);
        }
        if closed {
            polls.collect(&close(author, 5));
        }
        polls.collect(&start);
        let mut item = post(start.clone(), &me).unwrap();
        polls.apply(&mut item, &me);
        let poll = item.poll.unwrap();
        assert_eq!(poll.closed, closed);
        assert_eq!(poll.hidden, !closed);
        assert_eq!(poll.choices[0].votes, 0);
        assert_eq!(poll.choices[1].votes, u64::from(closed));
        assert_eq!(poll.choices[1].selected, closed);
        assert_eq!(poll.choices[0].selected, !closed);
    }
}
