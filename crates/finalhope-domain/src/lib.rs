//! Delivery states of an outgoing message (ADR-0029).

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryState {
    Draft,
    /// Saved durably on this device.
    Queued,
    WaitingForPeer,
    Transmitting,
    /// The next device took it. Says nothing about the recipient.
    SentToPeer,
    /// Another person's device carries it. Says nothing about the recipient.
    Relayed,
    /// The recipient's device signed a receipt.
    Delivered,
    Read,
    FailedRetryable,
    FailedPermanent,
    Expired,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a message cannot go from {from:?} to {to:?}")]
pub struct InvalidTransition {
    pub from: DeliveryState,
    pub to: DeliveryState,
}

impl DeliveryState {
    pub const ALL: [Self; 12] = [
        Self::Draft,
        Self::Queued,
        Self::WaitingForPeer,
        Self::Transmitting,
        Self::SentToPeer,
        Self::Relayed,
        Self::Delivered,
        Self::Read,
        Self::FailedRetryable,
        Self::FailedPermanent,
        Self::Expired,
        Self::Cancelled,
    ];

    /// The name used in the database and the interface.
    pub fn name(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Queued => "queued",
            Self::WaitingForPeer => "waiting_for_peer",
            Self::Transmitting => "transmitting",
            Self::SentToPeer => "sent_to_peer",
            Self::Relayed => "relayed",
            Self::Delivered => "delivered",
            Self::Read => "read",
            Self::FailedRetryable => "failed_retryable",
            Self::FailedPermanent => "failed_permanent",
            Self::Expired => "expired",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.name() == name)
    }

    fn next(self) -> &'static [Self] {
        use DeliveryState::*;
        match self {
            Draft => &[Queued, Cancelled],
            Queued | WaitingForPeer => &[
                WaitingForPeer,
                Transmitting,
                FailedPermanent,
                Expired,
                Cancelled,
            ],
            Transmitting => &[
                SentToPeer,
                Relayed,
                Delivered,
                FailedRetryable,
                FailedPermanent,
                Expired,
            ],
            SentToPeer => &[
                Relayed,
                Delivered,
                FailedRetryable,
                FailedPermanent,
                Expired,
            ],
            // Sent directly after all, when the recipient comes near.
            Relayed => &[Transmitting, Delivered, FailedRetryable, Expired],
            FailedRetryable => &[
                WaitingForPeer,
                Transmitting,
                Delivered,
                FailedPermanent,
                Expired,
                Cancelled,
            ],
            Delivered => &[Read],
            // A signed receipt can arrive late. It is still the truth.
            Expired | Cancelled => &[Delivered],
            Read | FailedPermanent => &[],
        }
    }

    pub fn advance(self, to: Self) -> Result<Self, InvalidTransition> {
        if self != to && self.next().contains(&to) {
            Ok(to)
        } else {
            Err(InvalidTransition { from: self, to })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::DeliveryState::{self, *};

    #[test]
    fn names_round_trip() {
        for state in DeliveryState::ALL {
            assert_eq!(DeliveryState::from_name(state.name()), Some(state));
        }
        assert_eq!(DeliveryState::from_name("sent"), None);
    }

    #[test]
    fn normal_path_works() {
        let path = [
            Draft,
            Queued,
            WaitingForPeer,
            Transmitting,
            SentToPeer,
            Relayed,
            Delivered,
            Read,
        ];
        for pair in path.windows(2) {
            assert_eq!(pair[0].advance(pair[1]), Ok(pair[1]));
        }
    }

    #[test]
    fn unsent_messages_can_never_look_delivered_or_read() {
        for state in [Draft, Queued, WaitingForPeer] {
            for claim in [SentToPeer, Relayed, Delivered, Read] {
                assert!(state.advance(claim).is_err(), "{state:?} -> {claim:?}");
            }
        }
        for state in DeliveryState::ALL {
            assert_eq!(state.advance(Read).is_ok(), state == Delivered);
        }
    }

    #[test]
    fn delivered_is_never_undone_and_stopped_messages_are_not_resent() {
        for state in DeliveryState::ALL {
            assert_eq!(Delivered.advance(state).is_ok(), state == Read);
            assert!(state.advance(state).is_err());
        }
        for stopped in [Expired, Cancelled, FailedPermanent] {
            for resend in [Queued, WaitingForPeer, Transmitting] {
                assert!(stopped.advance(resend).is_err());
            }
        }
    }
}
