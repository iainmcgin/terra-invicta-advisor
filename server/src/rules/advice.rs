//! Texts for the player's advisor that are not from the game: which direction to take, what
//! can be done in a phase, and how to coach. `lookup_rules` gives each by its name.

use serde_json::{Value, json};

use crate::names::fold;

pub(super) struct Advice {
    pub topic: &'static str,
    pub read_when: &'static str,
    pub text: &'static str,
}

pub(super) const ADVICE: [Advice; 3] = [
    Advice {
        topic: "strategy",
        read_when: "Once per chat, again only if you no longer have it, before you plan a phase or say what to aim for: the phases of \
            a campaign, what limits growth, space, Earth and rivals.",
        text: include_str!("../strategy.md"),
    },
    Advice {
        topic: "decisions",
        read_when: "Once per chat, again only if you no longer have it, before you plan a phase: everything that a councilor, XP, Money and \
            Influence can be used for, and when each is worth it.",
        text: include_str!("../decisions.md"),
    },
    Advice {
        topic: "coaching",
        read_when: "When the player asks about resources, councilors, or how to choose: reserves, \
            roles, and the steps that narrow a phase to a few missions.",
        text: include_str!("../coaching.md"),
    },
];

const HOW_TO_READ: &str = "Written for this server, not by the game. Rules marked [R] were checked \
    in the game's files. All the rest is judgement: call it that, and prefer what the game and the \
    other tools show.";

/// The whole text, only for its exact name: other words are for the game's own rules.
pub(super) fn find(query: &str) -> Option<&'static Advice> {
    let wanted = fold(query);
    ADVICE.iter().find(|advice| advice.topic == wanted)
}

impl Advice {
    pub fn answer(&self) -> Value {
        json!({ "title": self.topic, "how_to_read": HOW_TO_READ, "text": self.text })
    }
}

pub(super) fn list() -> Value {
    ADVICE
        .iter()
        .map(|advice| json!({ "topic": advice.topic, "read_when": advice.read_when }))
        .collect()
}
