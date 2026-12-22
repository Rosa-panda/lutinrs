//! App-owned telecom callback descriptors and transaction state.
pub use crate::telecom_state::{
    AppCallSession, CallDirection, CallOrigin, CallPhase, CallTransition, Completion,
    PendingTransition, TransactionError, TransactionId,
};

/// Exact Android API 34+ call-control and event callback class contracts.
/// These are only declarations for build-time DEX / runtime JNI binding;
/// they never register an account or a callback with Telecom.
/// The adapter must implement every method and own all callback lifetimes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VoipCallbackClass {
    Control,
    Event,
    Outcome,
}
const CONTROL_METHODS: &[crate::Method<'static>] = &[
    crate::Method {
        name: "onSetActive",
        params: &["Ljava/util/function/Consumer;"],
        ret: "V",
    },
    crate::Method {
        name: "onSetInactive",
        params: &["Ljava/util/function/Consumer;"],
        ret: "V",
    },
    crate::Method {
        name: "onAnswer",
        params: &["I", "Ljava/util/function/Consumer;"],
        ret: "V",
    },
    crate::Method {
        name: "onDisconnect",
        params: &[
            "Landroid/telecom/DisconnectCause;",
            "Ljava/util/function/Consumer;",
        ],
        ret: "V",
    },
    crate::Method {
        name: "onCallStreamingStarted",
        params: &["Ljava/util/function/Consumer;"],
        ret: "V",
    },
];
const EVENT_METHODS: &[crate::Method<'static>] = &[
    crate::Method {
        name: "onCallEndpointChanged",
        params: &["Landroid/telecom/CallEndpoint;"],
        ret: "V",
    },
    crate::Method {
        name: "onAvailableCallEndpointsChanged",
        params: &["Ljava/util/List;"],
        ret: "V",
    },
    crate::Method {
        name: "onMuteStateChanged",
        params: &["Z"],
        ret: "V",
    },
    crate::Method {
        name: "onVideoStateChanged",
        params: &["I"],
        ret: "V",
    },
    crate::Method {
        name: "onCallStreamingFailed",
        params: &["I"],
        ret: "V",
    },
    crate::Method {
        name: "onEvent",
        params: &["Ljava/lang/String;", "Landroid/os/Bundle;"],
        ret: "V",
    },
];
// OutcomeReceiver is generic; the actual interface methods are erased.
const OUTCOME_METHODS: &[crate::Method<'static>] = &[
    crate::Method {
        name: "onResult",
        params: &["Ljava/lang/Object;"],
        ret: "V",
    },
    crate::Method {
        name: "onError",
        params: &["Ljava/lang/Throwable;"],
        ret: "V",
    },
];
impl VoipCallbackClass {
    /// Use separate app-bundled class identities. Do not share one instance
    /// across independent sessions/transactions, or register these with any
    /// non-owned Telecom handle. Streaming is not implemented by the library.
    pub const fn spec(self, class: &str) -> crate::InterfaceSpec<'_> {
        let (interface, methods) = match self {
            Self::Control => ("Landroid/telecom/CallControlCallback;", CONTROL_METHODS),
            Self::Event => ("Landroid/telecom/CallEventCallback;", EVENT_METHODS),
            Self::Outcome => ("Landroid/os/OutcomeReceiver;", OUTCOME_METHODS),
        };
        crate::InterfaceSpec::new(class, interface, methods)
    }
}
#[cfg(test)]
mod callback_tests {
    use super::*;
    #[test]
    fn exact_erased_api35_signatures_and_dex() {
        let control = VoipCallbackClass::Control.spec("Ldev/lutinrs/VoipControl;");
        let event = VoipCallbackClass::Event.spec("Ldev/lutinrs/VoipEvent;");
        let result = VoipCallbackClass::Outcome.spec("Ldev/lutinrs/VoipOutcome;");
        assert_eq!(control.methods().len(), 5);
        assert_eq!(event.methods().len(), 6);
        assert_eq!(result.methods().len(), 2);
        assert_eq!(
            control.methods()[2].jni_signature().unwrap(),
            "(ILjava/util/function/Consumer;)V"
        );
        assert_eq!(
            control.methods()[3].jni_signature().unwrap(),
            "(Landroid/telecom/DisconnectCause;Ljava/util/function/Consumer;)V"
        );
        assert_eq!(event.methods()[2].jni_signature().unwrap(), "(Z)V");
        assert_eq!(
            result.methods()[0].jni_signature().unwrap(),
            "(Ljava/lang/Object;)V"
        );
        assert_eq!(
            result.methods()[1].jni_signature().unwrap(),
            "(Ljava/lang/Throwable;)V"
        );
        for spec in [control, event, result] {
            assert!(spec.emit_dex().unwrap().starts_with(b"dex\n"));
        }
    }
}
