use super::{
    input::*,
    queue::{CAPACITY, Queue},
};
use Gesture::*;
use Phase::*;

fn sample(action: i32, index: usize, xs: &[(i32, f32)]) -> Sample {
    let mut contacts = [Contact::default(); MAX];
    for (dst, &(id, x)) in contacts.iter_mut().zip(xs) {
        *dst = Contact { id, x, y: 4. };
    }
    Sample {
        time_ns: 9,
        action,
        index,
        device: 1,
        flags: 0,
        count: xs.len(),
        contacts,
        pointer: Pointer::default(),
    }
}

fn down() -> Sample {
    sample(DOWN, 0, &[(7, 100.)])
}

fn wheel(modifiers: i32, ticks: f32) -> Sample {
    let mut s = sample(SCROLL, 0, &[(0, 110.)]);
    s.device = 42;
    s.pointer.wheel = [0., ticks];
    s.pointer.modifiers = modifiers;
    s
}

#[test]
fn scroll_and_zoom_preserve_pointer_position_and_modifiers() {
    let events = play(&[
        wheel(0, -1.),
        wheel(SHIFT, 1.),
        wheel(CTRL, 1.),
        wheel(CTRL, -1.),
    ]);
    let point = Contact {
        id: 0,
        x: 110.,
        y: 4.,
    };
    assert_eq!(events[0], Wheel(point, [0., -1.], 0));
    assert_eq!(events[1], Wheel(point, [1., 0.], SHIFT));
    assert!(matches!(events[2..], [
        Pinch(Start, 110., 4., 0.),
        Pinch(Move, 110., 4., up),
        Pinch(End, 110., 4., 0.),
        Pinch(Start, 110., 4., 0.),
        Pinch(Move, 110., 4., down),
        Pinch(End, 110., 4., 0.),
    ] if up > 0. && down < 0. && ((1. + up) * (1. + down) - 1.).abs() < 1e-5));
    assert!(!wheel(0, f32::NAN).valid());
    let mut events = Vec::new();
    Recognizer::default().process(&wheel(CTRL, 1.), |_| false, |g| events.push(g));
    assert_eq!(events, [Wheel(point, [0., 1.], CTRL)]);
}

#[test]
fn pointer_events_do_not_steal_a_touch_or_start_a_tap() {
    let hover = || sample(HOVER_MOVE, 0, &[(0, 10.)]);
    let exit = sample(HOVER_EXIT, 0, &[(0, 10.)]);
    let events = play(&[
        hover(),
        exit,
        down(),
        wheel(CTRL, 0.5),
        hover(),
        sample(UP, 0, &[(7, 100.)]),
    ]);
    assert!(matches!(
        events[..],
        [
            Hover(_, false, 0),
            Hover(_, true, 0),
            Touch(1, Start, _),
            Touch(1, End, _)
        ]
    ));
}

#[test]
fn stylus_force_is_normalized_and_never_leaks_to_another_pointer() {
    let mut s = down();
    let point = s.contacts[0];
    assert_eq!(s.force(Start, point), None);
    s.pointer.pressure = Some(0.25);
    assert_eq!(s.force(Move, point), Some(0.25));
    assert_eq!(s.force(Cancel, point), None);
    assert_eq!(s.force(Move, Contact { id: 1, ..point }), None);
    s.pointer.pressure = Some(1.5);
    assert_eq!(s.force(Move, point), Some(1.));
    s.pointer.pressure = Some(f32::NAN);
    assert_eq!(s.force(Move, point), None);
}
fn pair() -> Sample {
    sample(ADD, 1, &[(7, 100.), (3, 200.)])
}
fn play(events: &[Sample]) -> Vec<Gesture> {
    let mut r = Recognizer::default();
    let mut out = vec![];
    for s in events {
        r.process(s, |_| true, |g| out.push(g));
    }
    out
}

#[test]
fn two_finger_translation_and_scale_are_atomic() {
    let events = play(&[
        down(),
        pair(),
        sample(MOVE, 0, &[(3, 210.), (7, 110.)]),
        sample(MOVE, 0, &[(7, 60.), (3, 260.)]),
        sample(REMOVE, 0, &[(3, 260.), (7, 60.)]),
        sample(UP, 0, &[(7, 60.)]),
    ]);
    assert_eq!(
        events,
        vec![
            Touch(1, Start, down().contacts[0]),
            Touch(1, Cancel, down().contacts[0]),
            Pinch(Start, 150., 4., 0.),
            Pinch(Move, 160., 4., 0.),
            Pinch(Move, 160., 4., 1.),
            Pinch(End, 160., 4., 0.)
        ]
    );
}

#[test]
fn third_finger_cannot_take_over_or_generate_a_tap() {
    let events = play(&[
        down(),
        pair(),
        sample(ADD, 1, &[(7, 100.), (1, 50.), (3, 200.)]),
        sample(REMOVE, 2, &[(7, 90.), (1, 50.), (3, 210.)]),
        sample(MOVE, 0, &[(1, 10.), (7, 120.)]),
        sample(UP, 0, &[(7, 130.)]),
        down(),
        sample(UP, 0, &[(7, 100.)]),
    ]);
    assert!(matches!(
        &events[3..],
        [
            Pinch(Move, ..),
            Pinch(End, ..),
            Touch(2, Start, _),
            Touch(2, End, _)
        ]
    ));
}

#[test]
fn collapse_rebases_and_cancellation_never_ends() {
    let mut canceled = sample(REMOVE, 1, &[(7, 100.), (3, 300.)]);
    canceled.flags = 0x20;
    let events = play(&[
        down(),
        pair(),
        sample(MOVE, 0, &[(7, 100.), (3, 100.)]),
        sample(MOVE, 0, &[(7, 100.), (3, 300.)]),
        canceled,
        sample(CANCEL, 0, &[]),
    ]);
    assert_eq!(
        events[3..],
        [Pinch(Move, 200., 4., 0.), Pinch(Cancel, 200., 4., 0.)]
    );
}

#[test]
fn rejects_invalid_coordinates_indices_and_duplicate_ids() {
    for invalid in [
        sample(MOVE, 0, &[(7, f32::NAN)]),
        sample(MOVE, 1, &[(7, 0.)]),
        sample(ADD, 1, &[(7, 0.), (7, 1.)]),
        sample(MOVE, 0, &[(32, 4.)]),
    ] {
        assert!(!invalid.valid());
        let events = play(&[down(), invalid, sample(UP, 0, &[(7, 100.)])]);
        assert!(matches!(
            events.as_slice(),
            [Touch(1, Start, _), Touch(1, Cancel, _)]
        ));
    }
}

#[test]
fn interrupted_drag_and_foreign_stream_cancel_once() {
    let mut foreign = sample(UP, 0, &[(7, 100.)]);
    foreign.device = 2;
    let events = play(&[down(), sample(MOVE, 0, &[(7, 23.)]), down(), foreign]);
    assert!(matches!(
        events.as_slice(),
        [
            Touch(1, Start, _),
            Touch(1, Move, _),
            Touch(1, Cancel, _),
            Touch(2, Start, _),
            Touch(2, Cancel, _)
        ]
    ));
}

#[test]
fn overload_cancels_before_stale_release_and_recovers() {
    let q = Queue::new();
    for _ in 0..CAPACITY {
        assert!(q.push(sample(UP, 0, &[(7, 100.)])));
    }
    assert!(!q.push(down()));
    assert_eq!(q.overflows(), 1);
    let mut resets = 0;
    q.drain(|s| {
        assert!(s.is_none());
        resets += 1
    });
    assert_eq!(resets, 1);
    assert!(q.push(down()));
    q.drain(|s| assert_eq!(s.unwrap().action, DOWN));
}

#[test]
fn recheck_covers_both_sides_of_clear_and_independent_revocation() {
    let q = Queue::new();
    assert!(q.request_wake());
    q.drain(|_| unreachable!());
    assert!(q.push(down()));
    assert!(!q.request_wake());
    assert!(q.rearm());
    assert!(q.request_wake());
    q.drain(|s| assert!(s.is_some()));
    assert!(!q.rearm());
    assert!(q.push(down()));
    assert!(q.request_wake());
    q.reset();
    q.drain(|s| assert!(s.is_none()));
    q.reset();
    assert!(q.rearm());
}

#[test]
fn a_second_finger_outside_the_zoom_region_preserves_the_primary_drag() {
    let mut recognizer = Recognizer::default();
    let mut gestures = Vec::new();
    for input in [
        down(),
        pair(),
        sample(MOVE, 0, &[(3, 210.), (7, 110.)]),
        sample(REMOVE, 0, &[(3, 210.), (7, 110.)]),
        sample(UP, 0, &[(7, 110.)]),
    ] {
        recognizer.process(&input, |contact| contact.x < 150., |g| gestures.push(g));
    }
    let moved = Contact {
        id: 7,
        x: 110.,
        y: 4.,
    };
    assert_eq!(
        gestures,
        [
            Touch(1, Start, down().contacts[0]),
            Touch(1, Move, moved),
            Touch(1, End, moved),
        ]
    );
}

#[test]
fn stale_time_and_loss_of_surface_cannot_commit_a_drag() {
    let mut old = sample(UP, 0, &[(7, 100.)]);
    old.time_ns -= 1;
    let events = play(&[
        down(),
        old,
        down(),
        sample(CANCEL, 0, &[]),
        sample(UP, 0, &[(7, 100.)]),
    ]);
    assert!(matches!(
        events.as_slice(),
        [
            Touch(1, Start, _),
            Touch(1, Cancel, _),
            Touch(2, Start, _),
            Touch(2, Cancel, _)
        ]
    ));
}
