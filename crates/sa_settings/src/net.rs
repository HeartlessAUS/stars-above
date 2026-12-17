//! # Settings for playing together (M7, plan G-0017)
//!
//! Category **Network**. These are this window's own choices (saved in its settings file); the numbers that change
//! how the game plays for everyone (the byte budget, who may use F5…) are the host's, in the F5 Network tab.
//! The game (`apps/mq_client/src/net_window.rs`) reads them.

use crate::{SettingDef, Value};

/// The Network settings (chained into [`crate::spike0_defs`]).
pub(crate) fn net_defs() -> Vec<SettingDef> {
    vec![
        SettingDef {
            key: "net.port",
            category: "Network",
            label: "Port to host on",
            help: "The UDP port your game listens on when you host (F5 Network → Host, or --host). If it's busy the next ones are tried (see \"Ports to try\"); F3 shows the one in use.",
            default: Value::Int(7777),
            range: Some((1024.0, 65535.0)),
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "net.port_tries",
            category: "Network",
            label: "Ports to try",
            help: "How many ports to try, starting at \"Port to host on\", before giving up (10 = that port and the next 9).",
            default: Value::Int(10),
            range: Some((1.0, 100.0)),
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "net.address",
            category: "Network",
            label: "Join address",
            help: "Where --join goes when it's given only a port, and where \"Open a second window\" joins. Only this PC for now: playing over a network comes later.",
            default: Value::Choice("127.0.0.1".into()),
            range: None,
            choices: &["127.0.0.1"],
            risk: None,
        },
        SettingDef {
            key: "net.inputs_per_message",
            category: "Network",
            label: "Inputs per message",
            help: "As a guest, each message to the host carries your last this-many ticks of input, so a click in a lost packet still arrives (the host uses each tick once).",
            default: Value::Int(3),
            range: Some((1.0, 10.0)),
            choices: &[],
            risk: Some("1 = a lost packet loses that tick's click or jump."),
        },
    ]
}
