use std::time::Instant;

use super::{AnswerKey, Answered, Came, Question, Questions};
use crate::cli::chair::keys::Key;
use crate::domain::screen::Text;

fn question(title: &str) -> Question {
    Question {
        title: title.to_string(),
        lines: Vec::new(),
        keys: vec![AnswerKey {
            key: Key::Char('y'),
            words: Text::from("yes"),
        }],
        came: Came::FromAKey,
    }
}

#[test]
fn questions_show_one_at_a_time_oldest_first() {
    let now = Instant::now();
    let mut questions = Questions::default();
    assert!(!questions.is_up());
    questions.ask(question("first"), now);
    questions.ask(question("second"), now);
    assert!(questions.is_up());
    assert_eq!(questions.shown().unwrap().0.title, "first");
    assert!(matches!(
        questions.key(Key::Char('y'), now),
        Answered::Chosen { .. }
    ));
    assert_eq!(questions.shown().unwrap().0.title, "second");
    assert_eq!(questions.key(Key::Char('x'), now), Answered::Nothing);
    assert!(matches!(
        questions.key(Key::Esc, now),
        Answered::Dismissed(_)
    ));
    assert!(!questions.is_up());
}

#[test]
fn key_typed_before_the_question_answers_nothing() {
    let now = Instant::now();
    let mut questions = Questions::default();
    questions.ask(question("late"), now);
    let before = now - std::time::Duration::from_millis(5);
    assert_eq!(questions.key(Key::Char('y'), before), Answered::Nothing);
    assert!(questions.is_up());
    assert!(matches!(
        questions.key(Key::Char('y'), now),
        Answered::Chosen { .. }
    ));
}

#[test]
fn question_that_came_by_itself_ignores_keys_for_a_moment() {
    let now = Instant::now();
    let mut questions = Questions::default();
    let mut q = question("alone");
    q.came = Came::ByItself;
    questions.ask(q, now);
    let soon = now + super::HUSH / 2;
    assert_eq!(questions.key(Key::Char('y'), soon), Answered::Nothing);
    assert_eq!(questions.key(Key::Esc, soon), Answered::Nothing);
    assert!(questions.is_up());
    assert!(matches!(
        questions.key(Key::Char('y'), now + super::HUSH),
        Answered::Chosen { .. }
    ));
}

#[test]
fn question_says_how_many_wait() {
    let now = Instant::now();
    let mut questions = Questions::default();
    for t in ["a", "b", "c"] {
        questions.ask(question(t), now);
    }
    let (_, at, of) = questions.shown().unwrap();
    assert_eq!((at, of), (1, 3));
    questions.drop_stale(|q| q.title != "b", now);
    assert_eq!(questions.shown().map(|(_, a, o)| (a, o)), Some((1, 2)));
}
