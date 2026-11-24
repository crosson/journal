//! Made-up words for `journal demo`. A hobby forum about small drones.

/// The made-up people: the name each gives themself, and a bio. Two pick
/// the same name, and one picks none, to show how names are shown.
pub const NAMES: [(Option<&str>, &str); 5] = [
    (Some("Sam"), "Freestyle, mostly. Breaks props weekly."),
    (Some("Rita"), "Builds long-range wings."),
    (Some("Sam"), "Tiny whoops in the living room."),
    (Some("Jo"), "Just started. Be nice!"),
    (None, ""),
];

pub const RULES: &str = "\
Welcome! Three rules:

1. Be kind.
2. Stay on topic.
3. No selling without asking the admins.

Mods may hide posts that break these.";

/// Topics after Admin: title, description, and how many posts each gets.
/// General gets more than a page, so \"Show more posts\" shows up.
pub const TOPICS: [(&str, &str, usize); 4] = [
    ("General", "Talk about anything.", 56),
    ("Builds", "Show off what you made.", 10),
    ("Help", "Stuck? Ask here.", 8),
    ("Off topic", "Not about drones at all.", 5),
];

pub const TITLES: [&str; 24] = [
    "First flight today",
    "Which battery do you use?",
    "Props keep breaking",
    "My 5 inch freestyle build",
    "Video lag at long range",
    "Best field near the river?",
    "Motor runs hot after two packs",
    "Soldering tips for beginners",
    "Crashed into a tree again",
    "Tiny whoop or 3 inch to start?",
    "Firmware update went wrong",
    "Rate my frame",
    "Night flying with LEDs",
    "Goggles: analog or digital?",
    "How do you carry your gear?",
    "Rain and electronics",
    "New camera mount design",
    "Simulator practice worth it?",
    "Range check results",
    "Lost my quad in tall grass",
    "Cheap radio that works",
    "Group fly this weekend?",
    "Wiring diagram help",
    "What got you into this?",
];

pub const BODIES: [&str; 10] = [
    "Went out this morning and it flew great. **Calm wind**, no crashes.",
    "I have tried a few:\n\n- 4S 1300mAh: light, short flights\n- 6S 1100mAh: \
     punchy\n- 4S 1500mAh: heavy but long\n\nWhat do you all like?",
    "Here is my setup:\n\n| Part | Choice |\n|-|-|\n| Frame | 5 inch |\n| Motors \
     | 2306 |\n| Props | tri-blade |\n\nOpen to ideas.",
    "Tried this in the config:\n\n```\nset motor_poles = 14\nsave\n```\n\nNo \
     change. Any ideas?",
    "Read [this guide](https://example.com/guide) first. It helped me a lot.",
    "> Always do a range check before a long flight.\n\nGood advice I ignored. \
     Lesson learned.",
    "Short one: *does anyone know* if the new board fits a 20mm stack?",
    "Took it apart, cleaned it, put it back.\nStill makes the noise.\nSending \
     it in.",
    "## Update\n\nFixed it! A loose wire on the third motor. ~~Bad motor~~ \
     Bad solder.",
    "Just wanted to say thanks to everyone here. Learned more in a month \
     than in a year alone.",
];

pub const COMMENTS: [&str; 16] = [
    "Nice! What motors?",
    "Same thing happened to me.",
    "Try lower rates at first.",
    "That looks clean.",
    "Check your solder joints.",
    "**Agree.** Can't go wrong with that.",
    "I'd go with the cheaper one to start.",
    "Did you update the firmware?",
    "Following, I have the same problem.",
    "Great photo!",
    "Props are cheap, crash a lot and learn.",
    "Watch the voltage under load.",
    "I'm in for the weekend.",
    "Fixed mine with a new capacitor.",
    "Ha, been there.",
    "Thanks, this helped.",
];
