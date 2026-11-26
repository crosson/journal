//! A long, marked-up debate for `journal demo`, so the app can be tried
//! with long posts and comments, links, quotes, and mentions. People are
//! numbered as in `demo.rs`: 0 is you, 1 to 5 are the made-up people.
//! In the words, "@[n]" is the n-th person in that entry's `mentions`.

pub const TITLE: &str = "Is 5.8 GHz a dead end? A long argument for leaving it behind";

/// Rita, who builds long-range wings, starts it.
pub const AUTHOR: usize = 2;

/// Sam (freestyle) and Jo.
pub const MENTIONS: &[usize] = &[1, 4];

pub const BODY: &str = r##"I have been chewing on this for months, and after last Sunday at the field I want to put it to the club properly. @[1], you will hate this. @[2], you asked me what band to buy for, so this is partly for you.

## The short version

I think we should stop treating **5.8 GHz video** as the default for new members. Not ban it. Just stop *recommending* it by habit.

## Why I think so

Three reasons, in order of how much they bother me:

1. **Range and walls.** Higher frequencies lose more to trees, bodies, and wet grass. At the river spot, I lose 5.8 video behind the big oak every single time. On 1.3 GHz I fly straight through it.
2. **The band is crowded.** Wi-Fi lives right next door, and every new router seems louder than the last.
3. **We pick it out of habit.** Most of us run 5.8 because the first kit we bought did, not because we compared.

Here is the rough comparison I keep coming back to:

| Band | Antenna size | Gets through trees | Crowded? | Legal hassle |
|-|-|-|-|-|
| 900 MHz | big | very well | not much | depends where you live |
| 1.3 GHz | medium | well | not much | needs a licence in many places |
| 2.4 GHz | small | okay | **very** | none |
| 5.8 GHz | tiny | poorly | getting worse | none |

## The deeper point

Part of why low bands go through things is the **Fresnel zone**: the football-shaped space around the straight line between you and the quad. If too much of it is blocked, you lose signal even with a clear line of sight. The zone is wider at lower frequencies, which sounds bad, but low frequencies also bend and soak through obstacles better. The [Wikipedia page on Fresnel zones](https://en.wikipedia.org/wiki/Fresnel_zone) explains it better than I can.

> Every band is a trade. The question is whether we chose ours, or whether it chose us.

## What I am *not* saying

- I am not saying 5.8 is useless. For racing in a tight park, tiny antennas are great.
- I am not saying everyone should get a licence. Some people never will, and that is fine.
- I am ~~saying the club should buy everyone new gear~~ not saying that. Someone asked last time.

So: should the club's beginner guide still say "start on 5.8"? Tell me why I'm wrong."##;

/// One reply in the thread.
pub struct Reply {
    pub author: usize,
    /// Quote the reply before this one.
    pub quote_last: bool,
    pub mentions: &'static [usize],
    pub text: &'static str,
}

pub const REPLIES: [Reply; 10] = [
    Reply {
        author: 1,
        quote_last: false,
        mentions: &[2],
        text: r##"@[1], you knew I would show up, so here I am.

I fly freestyle in the park by the school. Tight gaps, trees, a playground I am very careful around. For that, **5.8 is not a habit, it is the right tool**:

- The antennas are tiny, so they survive crashes. I crash a *lot*.
- Short range is a feature. My signal dies before it bothers anyone across the road.
- Everyone at the park is on 5.8, so we can share channels and take turns.

Your table is fair, but it leaves out the column that matters most to me: **how much does it cost to break it**. A 5.8 antenna is cheap. A 900 MHz antenna snapped off in a tree is a sad afternoon.

I think the real split is *what kind of flying* you do. Long range people should think hard about lower bands. Park people should keep 5.8 and stop apologising for it."##,
    },
    Reply {
        author: 2,
        quote_last: true,
        mentions: &[1],
        text: r##"Okay, that is a good column to add, and I will steal it. @[1], cheap antennas are a real argument.

But I think "short range is a feature" proves my point about *habit*. You chose 5.8 because it fits the park. That is a real choice. My worry is the new member who reads "start on 5.8", buys it, then drives out to the river with us and wonders why the video breaks up behind every tree.

Maybe the guide should ask a question first:

```
Where will you fly most?
  small park, close in   -> 5.8 GHz
  open fields, far out   -> think about a lower band
  not sure yet           -> 5.8, and ask us before upgrading
```

That is all I want, really. A question before the answer."##,
    },
    Reply {
        author: 3,
        quote_last: false,
        mentions: &[1, 2],
        text: r##"I fly tiny whoops in my living room, so I am here mostly for the philosophy.

@[1] and @[2] are both talking about range and antennas, but there is a bigger question hiding in this thread: **who does the spectrum belong to?**

The unlicensed bands are a shared field, like the common grazing land in old villages. Anyone can use it, nobody owns it, and if everyone turns up the power at once, it gets ruined for all of us. Economists call this the [tragedy of the commons](https://en.wikipedia.org/wiki/Tragedy_of_the_commons).

> The 5.8 band is not "free". It is *shared*. Those are not the same thing.

So when we pick a band, we are not only choosing what works for us. We are choosing which crowd to join, and how loud to be in it. A club guide that sends fifty new people to the same band every spring is, in a small way, a policy about the commons.

I am not sure that changes the answer. But I think it changes the *question*."##,
    },
    Reply {
        author: 4,
        quote_last: false,
        mentions: &[3],
        text: r##"I'm the beginner this whole thread is apparently about, so hi! 👋

Honestly, @[1], the commons thing is the first time I've understood why people care so much about this. I just bought what the shop had.

Questions from someone who knows nothing:

1. If I get a licence, can I use the lower bands for everything, or only some things?
2. Is there a simple page that says which bands are free to use where I live? I found the [ISM band page](https://en.wikipedia.org/wiki/ISM_radio_band) but it is a lot.
3. If I switch later, do I have to throw away my goggles?

Sorry if these are dumb. The table in the first post really helped, though."##,
    },
    Reply {
        author: 5,
        quote_last: false,
        mentions: &[4],
        text: r##"@[1] not dumb at all. Short answers, then a long one, because this thread deserves long ones.

**Short answers**

1. A licence usually opens certain bands at certain powers. It does not open everything, and you must still follow the rules for each band.
2. Your country's radio regulator publishes the real rules. Wikipedia is a start, not the law.
3. Often, yes, at least the video receiver part. Some goggles take plug-in modules.

**The long answer**

I want to push back on everyone a little. We keep talking about bands as if the band is the whole story. It isn't. How much you can get through a channel depends on the bandwidth and how loud your signal is compared to the noise. That's the [Shannon–Hartley theorem](https://en.wikipedia.org/wiki/Shannon%E2%80%93Hartley_theorem), and it's the closest thing radio has to a law of nature.

In plain words:

- **More bandwidth** means more picture, if the noise stays low.
- **More noise** (crowded band, Wi-Fi next door) means less picture, whatever you do.
- **A lower band** often has less bandwidth to give you, so the picture may be worse even when the signal is better.

So the real trade is not "low band good, high band bad". It's *clean and narrow* versus *wide and noisy*. Rita wants clean. Sam wants cheap and wide. Both are right for their fields."##,
    },
    Reply {
        author: 2,
        quote_last: true,
        mentions: &[5],
        text: r##"This is the best reply so far, and I say that as the person it disagrees with.

@[1] is right that I skipped bandwidth. Digital video on a narrow low band can look *worse* than analogue on a busy 5.8 channel, even when the signal is stronger. I've seen it. It looks like watching through a frosted window.

Let me update my position, in public, because I think we should do more of that here:

### What I still believe

- New members should be **asked** where they will fly before being told what to buy.
- Long-range flyers should know the lower bands exist.

### What I no longer believe

- ~~That 5.8 is a dead end.~~ It's a good fit for a lot of flying.
- ~~That lower is simply better.~~ It's better for *getting through things*, and worse for *carrying a lot of picture*.

The title of this thread aged badly in about a day. I'm leaving it as a warning to myself."##,
    },
    Reply {
        author: 0,
        quote_last: false,
        mentions: &[2, 3],
        text: r##"Admin hat on for a second, then off again.

Thank you all. This is exactly the kind of thread I hoped this forum would have: long, a bit nerdy, people changing their minds in public, nobody being nasty. @[1], updating your post like that took guts.

**For the beginner guide**, here is what I'll draft, and I'll post it in Admin for comments before changing anything:

> **Choosing a video band.** First ask: where will you fly most? Close in, with lots of crashes: 5.8 GHz is cheap and tough. Far out, past trees: ask in Help about lower bands, and check your local rules first.

Admin hat off. @[2], I keep thinking about your commons point. We could add a line asking people to use the *lowest power that works*. It costs nothing and it's polite to everyone else in the field, and the band."##,
    },
    Reply {
        author: 3,
        quote_last: true,
        mentions: &[],
        text: r##"Lowest power that works: yes, please. That's the whole commons idea in one line.

One more philosophical worry and then I'll go back to my whoops. A rule like that only works if people *can see* when they're being loud. In the old villages you could see whose sheep were on the field. On 5.8 you can't see whose transmitter is ruining your picture.

So maybe the guide should also say how to *check*:

- Turn on your goggles with your quad off, and look at each channel.
- If a channel is full of snow with nobody flying, something nearby is loud.
- Tell the group which channel you're on, every time, out loud.

Being seen is half of being polite."##,
    },
    Reply {
        author: 1,
        quote_last: false,
        mentions: &[2, 0],
        text: r##"Fine. I admit it. This thread was good. 😄

@[1], I'll take your question idea for the park group too. We get new people every weekend who bought long-range gear for a park the size of a tennis court.

@[2], the draft is good. Two small edits:

1. Say "**tough**" before "cheap". People hear "cheap" and think "bad".
2. Add a link to the Help topic so people know where to ask.

And for the record: I still think anyone who flies a 7 inch at the river is a little bit mad. But now I understand *why* they're mad, which is progress."##,
    },
    Reply {
        author: 4,
        quote_last: false,
        mentions: &[1, 5],
        text: r##"Reading all of this back, I learned more from one argument than from a month of videos.

Summary, for anyone who scrolls straight to the end (no judgement, I do it too):

| Who | Thinks | Because |
|-|-|-|
| Rita | ask before you recommend | habit isn't a reason |
| Sam (freestyle) | 5.8 is right for parks | tough, cheap, short range |
| Sam (whoops) | spectrum is a commons | shared isn't free |
| the one with no name | it's about noise and bandwidth | Shannon says so |
| Admin | ask first, lowest power | polite to everyone |

Thanks @[1] and @[2] especially. I'm keeping 5.8 for now, and I'll ask in Help before I buy anything else."##,
    },
];
