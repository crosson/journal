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

pub const BODIES: [&str; 13] = [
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
    "## Build log: my first 7 inch long-range quad\n\n\
     I finally finished the build I have been planning since spring, so here \
     is the whole story, mistakes and all. It is long. Grab a coffee.\n\n\
     ### Why 7 inch\n\n\
     I mostly fly over open fields and along the river, and I wanted flights \
     of 15 minutes or more without a heavy 6S pack. Everyone I asked said the \
     same thing: bigger props, lower kV motors, and a light frame. A 5 inch \
     can do it, but it works hard the whole time.\n\n\
     ### Parts\n\n\
     | Part | Choice | Weight |\n|-|-|-|\n\
     | Frame | 7 inch, 5mm arms | 142 g |\n\
     | Motors | 2806.5, 1300kV | 4 x 48 g |\n\
     | Props | 7 inch bi-blade | 4 x 6 g |\n\
     | Stack | 45A, 30x30 | 21 g |\n\
     | Camera | digital, 1080p | 30 g |\n\
     | GPS | small, with compass | 9 g |\n\n\
     All up with a 6S 4000mAh Li-ion pack it comes to about 900 g.\n\n\
     ### The build\n\n\
     1. Frame first. I put thread lock on every arm screw, which I never \
     used to do. Seven inch arms flex more than you think.\n\
     2. Motors next, with the wires cut to length *before* soldering. On my \
     last build I left them long and spent an evening tucking them in.\n\
     3. The stack went in on soft mounts. I had a jello problem on the old \
     quad and I am sure the hard mounts were part of it.\n\
     4. GPS on a short mast at the back, as far from the video transmitter \
     as I could get it.\n\n\
     The one real mistake: I soldered the receiver to the wrong UART and then \
     spent an hour wondering why it would not bind. Check the board diagram \
     twice. Then a third time.\n\n\
     ### First flights\n\n\
     The maiden was in almost no wind. It hovered at about 35% throttle, \
     which is lower than I expected, and the GPS locked 11 satellites in \
     under a minute. I flew a slow square around the field, landed, and \
     checked the motor temperatures: warm, not hot.\n\n\
     Second flight I pushed it out along the river. 14 minutes, landing at \
     3.4 V per cell, with plenty of signal the whole way. On the way back I \
     noticed a little wobble in fast descents. I think it is prop wash, and \
     I will look at the D term next.\n\n\
     ### What I would change\n\n\
     - A lighter camera. 30 g on the nose makes it a bit front-heavy.\n\
     - Longer battery straps. The Li-ion pack is fatter than a LiPo.\n\
     - Rubber feet on the arms, because landing in long grass is hard on \
     the props.\n\n\
     Thanks to everyone who answered my questions over the last few months. \
     If you are thinking about a long-range build, ask away below.",
    "So this is a strange one, and I would love some ideas before I give \
     up and buy a new board.\n\n\
     Two weeks ago my quad started dropping out of the sky for about half a \
     second, then catching itself. It only happens about once a flight, and \
     never when I am hovering. It always happens when I punch the throttle \
     after a dive.\n\n\
     Things I have tried so far, in order:\n\n\
     1. New battery. Same thing on three different packs, so it is not one \
     tired pack.\n\
     2. Checked every solder joint with a magnifier. They all look shiny \
     and full. I redid the battery lead anyway.\n\
     3. Looked at the black box log. Right at the drop, the motor outputs \
     all go to zero for about 400 ms, and the voltage sags hard just before \
     it. The receiver signal stays fine the whole time.\n\
     4. Turned on a bigger capacitor on the battery pads, 1000 uF low ESR. \
     It got a little better, maybe. Hard to say from three flights.\n\n\
     My guess is that the board browns out when the voltage sags, and the \
     flight controller resets. But a reset should take longer than 400 ms, \
     shouldn't it? And it comes back armed, which I did not think it would \
     do after a real reset.\n\n\
     > If the motors all stop at once, look at power first, signal second.\n\n\
     That was advice from the old club wiki, and it is why I started with \
     the batteries. I am now wondering about the ESC itself. Has anyone seen \
     an ESC cut all four motors for a moment like this? Is there a setting \
     for a low voltage cut-off that I might have turned on by mistake?\n\n\
     I will post the log if anyone wants to look at it. Thanks for reading \
     this far.",
    "# A beginner's guide to your first season\n\n\
     Every spring we get a wave of new members, and the same questions come \
     up. This is my attempt to put the answers in one place. Corrections are \
     welcome.\n\n\
     ## Start on a simulator\n\n\
     Spend ten hours on a simulator before you fly anything real. It costs \
     nothing, you can crash a thousand times, and your thumbs learn the \
     sticks. When you do go outside, you will be surprised how much carries \
     over.\n\n\
     ## Your first real quad\n\n\
     Buy something small and cheap first. A small quad with prop guards will \
     survive the crashes that would end a 5 inch. You will crash. Everyone \
     does. The goal of the first season is to learn, not to look good.\n\n\
     ## Batteries\n\n\
     LiPo batteries deserve respect:\n\n\
     - Charge them on a fireproof surface, and never leave them alone.\n\
     - Store them at about 3.8 V per cell if you won't fly for a week.\n\
     - A puffy battery is done. Do not fly it, do not charge it.\n\n\
     ## Where to fly\n\n\
     Check the local rules first. Then find a big open field with no people, \
     no roads, and no power lines. Ask at the club: members know the good \
     spots, and many of us fly together on weekend mornings.\n\n\
     ## The first week of flying\n\n\
     Keep it simple. Hover. Fly a slow circle. Land. Do it again. Then try \
     a figure eight. Do not try flips until you can fly a clean figure eight \
     both ways without thinking about it.\n\n\
     ## When things go wrong\n\n\
     Write down what happened right away, while you remember. Then post it \
     here with as much detail as you can: what you were doing, what the quad \
     did, and what you have tried. The more you tell us, the faster someone \
     can help.\n\n\
     Have a great first season, and see you at the field.",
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
