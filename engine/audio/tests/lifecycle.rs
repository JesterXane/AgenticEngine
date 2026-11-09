//! Unlock, focus, interruption and failure as a pure state machine, driven against a fake
//! context the way Meat Grinder's tests drive a fake `AudioContext` (steps 7 and 9, the logic
//! that doesn't need the worklet).

use engine_audio::{Action, AudioState, DeviceState, Lifecycle};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// A stand-in for an `AudioContext` or a native stream.
struct Fake {
    device: DeviceState,
    /// Whether `resume()` succeeds (the page has had a user activation, or the OS allows it).
    can_resume: bool,
    /// Whether `resume()` answers at all (iOS 26 Home Screen apps: it may never return).
    answers: bool,
    log: Vec<Action>,
}

impl Fake {
    fn new(device: DeviceState) -> Self {
        Fake {
            device,
            can_resume: true,
            answers: true,
            log: Vec::new(),
        }
    }

    /// Carries out an action the way a host would, reporting back to the lifecycle.
    fn run(&mut self, life: &mut Lifecycle, action: Option<Action>) {
        let Some(action) = action else { return };
        self.log.push(action);
        match action {
            Action::FadeOut | Action::FadeIn => {}
            Action::Suspend => {
                self.device = DeviceState::Suspended;
                let next = life.device(DeviceState::Suspended);
                self.run(life, next);
            }
            Action::Resume => {
                if !self.answers {
                    return;
                }
                if self.can_resume {
                    self.device = DeviceState::Running;
                    let next = life.device(DeviceState::Running);
                    self.run(life, next);
                } else {
                    life.resume_failed();
                }
            }
        }
    }
}

#[test]
fn a_locked_context_resumes_on_each_gesture_until_it_runs() {
    let mut life = Lifecycle::locked();
    let mut fake = Fake::new(DeviceState::Suspended);
    assert_eq!(life.state(), AudioState::Locked);
    fake.can_resume = false;
    let action = life.gesture();
    fake.run(&mut life, action);
    assert_eq!(
        life.state(),
        AudioState::Locked,
        "a refused resume stays locked"
    );
    fake.can_resume = true;
    let action = life.gesture();
    fake.run(&mut life, action);
    assert_eq!(life.state(), AudioState::Running);
    assert_eq!(fake.log, [Action::Resume, Action::Resume, Action::FadeIn]);
    assert_eq!(life.gesture(), None, "nothing to do once running");
}

#[test]
fn focus_does_nothing_while_locked() {
    let mut life = Lifecycle::locked();
    assert_eq!(life.focus(false), None);
    assert_eq!(life.focus(true), None, "only a gesture unlocks");
    assert_eq!(life.state(), AudioState::Locked);
}

#[test]
fn losing_focus_ramps_to_silence_then_suspends_and_focus_resumes() {
    let mut life = Lifecycle::running();
    let mut fake = Fake::new(DeviceState::Running);
    let action = life.focus(false);
    fake.run(&mut life, action);
    assert_eq!(fake.log, [Action::FadeOut], "the ramp comes first");
    let action = life.faded_out();
    fake.run(&mut life, action);
    assert_eq!(fake.log, [Action::FadeOut, Action::Suspend]);
    assert_eq!(fake.device, DeviceState::Suspended);
    assert_eq!(
        life.state(),
        AudioState::Running,
        "a suspend of our own isn't a failure"
    );
    let action = life.focus(true);
    fake.run(&mut life, action);
    assert_eq!(
        fake.log,
        [
            Action::FadeOut,
            Action::Suspend,
            Action::Resume,
            Action::FadeIn
        ]
    );
    assert_eq!(fake.device, DeviceState::Running);
}

#[test]
fn focus_back_during_the_ramp_fades_in_without_suspending() {
    let mut life = Lifecycle::running();
    let mut fake = Fake::new(DeviceState::Running);
    let action = life.focus(false);
    fake.run(&mut life, action);
    let action = life.focus(true);
    fake.run(&mut life, action);
    assert_eq!(life.faded_out(), None, "a late ramp end doesn't suspend");
    assert_eq!(fake.log, [Action::FadeOut, Action::FadeIn]);
}

#[test]
fn repeated_focus_reports_are_ignored() {
    let mut life = Lifecycle::running();
    assert_eq!(life.focus(true), None);
    assert_eq!(life.focus(false), Some(Action::FadeOut));
    assert_eq!(life.focus(false), None);
}

#[test]
fn an_interruption_is_reported_and_retried_on_the_next_gesture() {
    let mut life = Lifecycle::running();
    let mut fake = Fake::new(DeviceState::Running);
    assert_eq!(life.device(DeviceState::Interrupted), None);
    assert_eq!(life.state(), AudioState::Interrupted);
    fake.device = DeviceState::Interrupted;
    let action = life.gesture();
    fake.run(&mut life, action);
    assert_eq!(life.state(), AudioState::Running);
    assert_eq!(fake.log, [Action::Resume, Action::FadeIn]);
}

#[test]
fn a_suspend_the_engine_didnt_ask_for_counts_as_an_interruption() {
    let mut life = Lifecycle::running();
    assert_eq!(life.device(DeviceState::Suspended), None);
    assert_eq!(life.state(), AudioState::Interrupted);
}

#[test]
fn a_resume_that_never_answers_is_retried_on_the_next_gesture() {
    let mut life = Lifecycle::running();
    let mut fake = Fake::new(DeviceState::Running);
    for action in [life.focus(false), life.faded_out()] {
        fake.run(&mut life, action);
    }
    fake.answers = false;
    let action = life.focus(true);
    fake.run(&mut life, action);
    assert_eq!(fake.device, DeviceState::Suspended, "still waiting");
    fake.answers = true;
    let action = life.gesture();
    fake.run(&mut life, action);
    assert_eq!(fake.device, DeviceState::Running);
    assert_eq!(life.state(), AudioState::Running);
}

#[test]
fn a_failed_resume_is_retried_on_each_update() {
    let mut life = Lifecycle::running();
    let mut fake = Fake::new(DeviceState::Running);
    for action in [life.focus(false), life.faded_out()] {
        fake.run(&mut life, action);
    }
    fake.can_resume = false;
    let action = life.focus(true);
    fake.run(&mut life, action);
    assert_eq!(life.state(), AudioState::Interrupted);
    let action = life.retry();
    fake.run(&mut life, action);
    assert_eq!(life.state(), AudioState::Interrupted, "still refused");
    fake.can_resume = true;
    let action = life.retry();
    fake.run(&mut life, action);
    assert_eq!(life.state(), AudioState::Running);
    assert_eq!(life.retry(), None);
}

#[test]
fn no_retries_while_unfocused() {
    let mut life = Lifecycle::running();
    let mut fake = Fake::new(DeviceState::Running);
    for action in [life.focus(false), life.faded_out()] {
        fake.run(&mut life, action);
    }
    assert_eq!(life.retry(), None);
    assert_eq!(life.gesture(), None);
}

#[test]
fn no_context_or_a_closed_one_fails_silently_for_good() {
    let mut life = Lifecycle::failed();
    assert_eq!(life.state(), AudioState::Failed);
    assert_eq!(life.gesture(), None);
    assert_eq!(life.focus(false), None);
    assert_eq!(life.device(DeviceState::Running), None);
    assert_eq!(life.state(), AudioState::Failed);

    let mut closed = Lifecycle::running();
    assert_eq!(closed.device(DeviceState::Closed), None);
    assert_eq!(closed.state(), AudioState::Failed);
    assert_eq!(closed.retry(), None);
}
