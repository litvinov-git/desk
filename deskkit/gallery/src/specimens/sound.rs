//! The sound card.

use super::*;

pub(super) fn lone_outputs(ui: &mut Ui, cx: &Ctx, event: OutputEvent) {
    let (rect, scale) = lone_column(ui);
    let mut outputs = Outputs::default();
    outputs.got(event);
    outputs.show(
        ui,
        Place { rect, scale, unit: scale, keys: &Default::default(), focused: true, pointed: cx.pointed, help: false },
    );
}

pub(super) fn hub_outputs(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let output = |description: &str, default| Output {
        name: description.into(),
        description: description.into(),
        default,
        input: false,
        level: Some(0.6),
        muted: false,
    };
    let outputs = vec![
        output("Built-in Audio Analog Stereo", true),
        Output { muted: true, ..output("WH-1000XM4", false) },
        output("HDMI / DisplayPort 3 of a graphics card with a very long name of its own, Digital Stereo", false),
    ];
    lone_outputs(ui, cx, OutputEvent::Listed(outputs));
}

pub(super) fn hub_outputs_failed(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_outputs(ui, cx, OutputEvent::Failed("pactl is not installed".into()));
}

pub(super) fn hub_outputs_empty(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    lone_outputs(ui, cx, OutputEvent::Listed(Vec::new()));
}

pub(super) fn hub_inputs(ui: &mut Ui, _: &mut State, cx: &Ctx) {
    let input = |description: &str, default| Output {
        name: description.into(),
        description: description.into(),
        default,
        input: true,
        level: Some(0.8),
        muted: false,
    };
    let (rect, scale) = lone_column(ui);
    let mut outputs = Outputs::default();
    let inputs = vec![input("Internal Microphone", true), input("USB Camera Analog Mono", false)];
    outputs.got(OutputEvent::Listed(inputs));
    outputs.panel(deskkit::nav::Direction::Right);
    outputs.show(
        ui,
        Place { rect, scale, unit: scale, keys: &Default::default(), focused: true, pointed: cx.pointed, help: false },
    );
}
