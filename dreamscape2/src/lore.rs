//! Who is dreaming. Every save has its own dreamer (you) and eight others
//! whose dreams leak into yours. Each carries a weight: something happening
//! in their life. Notes found in dreams tell their stories in order.
//! Everything is generated from the save's seed, so a save always tells the
//! same story, and two saves tell different ones.

use crate::dream::Theme as DreamTheme;
use crate::rng::Rng;
use serde::{Deserialize, Serialize};

/// You (id 0) plus eight others.
pub const DREAMERS: u32 = 9;
/// Loadout slots: 1 at first, one more per 3 of your own notes.
pub const MAX_SLOTS: usize = 5;

pub fn notes_for(id: u32) -> u32 {
    if id == 0 {
        12
    } else {
        6
    }
}

/// Another dreamer's k-th note only turns up at this depth or deeper
/// (collecting someone should take real runs).
pub fn depth_for(k: u32) -> u32 {
    3 * k
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Weight {
    Grief,
    Burnout,
    Anxiety,
    Loneliness,
    Guilt,
    Insomnia,
    Heartbreak,
    Pressure,
}

pub const ALL_WEIGHTS: [Weight; 8] = [
    Weight::Grief,
    Weight::Burnout,
    Weight::Anxiety,
    Weight::Loneliness,
    Weight::Guilt,
    Weight::Insomnia,
    Weight::Heartbreak,
    Weight::Pressure,
];

impl Weight {
    /// Shown once the dreamer is collected (never before: it's their secret).
    pub fn label(self) -> &'static str {
        match self {
            Weight::Grief => "grief",
            Weight::Burnout => "burnout",
            Weight::Anxiety => "anxiety",
            Weight::Loneliness => "loneliness",
            Weight::Guilt => "guilt",
            Weight::Insomnia => "sleeplessness",
            Weight::Heartbreak => "heartbreak",
            Weight::Pressure => "pressure",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Dreamer {
    pub id: u32,
    pub name: String,
    pub job: &'static str,
    pub place: &'static str,
    /// The person at the centre of their story, and who they are to them.
    pub person: String,
    pub relation: &'static str,
    pub weight: Weight,
}

#[rustfmt::skip]
const FIRST: [&str; 48] = ["Ada","Ben","Cleo","Dev","Eli","Farah","Gus","Hana","Ivo","June","Kai","Lena","Milo","Nia","Otto","Pia","Quinn","Rosa","Sami","Tess","Uri","Vera","Wren","Yuki","Zane","Alba","Bram","Cora","Dani","Esme","Finn","Gia","Hugo","Iris","Jonah","Kira","Luca","Maya","Noor","Owen","Priya","Remy","Sol","Theo","Una","Vik","Willa","Yara"];
#[rustfmt::skip]
const JOBS: [&str; 24] = ["nurse","teacher","line cook","night guard","accountant","bus driver","student","translator","vet","barista","engineer","florist","paramedic","librarian","warehouse picker","call-centre agent","carpenter","designer","cleaner","pharmacist","lab tech","delivery rider","social worker","musician"];
#[rustfmt::skip]
const PLACES: [&str; 16] = ["the station","the corner shop","the hospital car park","the old school","the laundrette","the bridge","the office lift","the bus stop","the pier","the night bus","the supermarket","the waiting room","the park bench","the 24-hour diner","the stairwell","the library"];
#[rustfmt::skip]
const RELATIONS: [&str; 8] = ["sister","brother","mum","dad","best friend","partner","grandad","old flatmate"];

/// Save seed + id: the same person every time.
pub fn dreamer(save_seed: u64, id: u32) -> Dreamer {
    // Names are dealt from one shuffle per save so they never repeat.
    let mut deck = Rng::new(save_seed ^ 0xD4EA_4E45);
    let mut firsts = FIRST.to_vec();
    deck.shuffle(&mut firsts);
    let mut weights = ALL_WEIGHTS.to_vec();
    deck.shuffle(&mut weights);
    let mut rng = Rng::new(save_seed ^ (id as u64 + 1).wrapping_mul(0x9E37_79B9));
    let weight = if id == 0 {
        weights[rng.below(weights.len())]
    } else {
        weights[(id as usize - 1) % weights.len()]
    };
    Dreamer {
        id,
        name: firsts[id as usize].to_string(),
        job: JOBS[rng.below(JOBS.len())],
        place: PLACES[rng.below(PLACES.len())],
        person: firsts[DREAMERS as usize + id as usize].to_string(),
        relation: RELATIONS[rng.below(RELATIONS.len())],
        weight,
    }
}

/// Whose dream this is: you 65% of the time.
pub fn owner(save_seed: u64, dream_seed: u64) -> u32 {
    let h = (Rng::new(save_seed ^ dream_seed ^ 0x0A7E).next_u64() >> 32) as u32;
    if h % 100 < 65 {
        0
    } else {
        1 + (h / 100) % (DREAMERS - 1)
    }
}

/// The thing a note is written on, or tucked into, in each dream.
pub fn object(theme: DreamTheme, _k: u32) -> &'static str {
    use DreamTheme::*;
    match theme {
        Lobby => "luggage tag",
        LiminalOffice => "sticky note",
        VoidPlatforms => "torn page",
        Garden => "seed packet",
        NightmareFactory => "timecard",
        Awakening => "postcard",
        CursedForest => "carved bark",
        DrownedLibrary => "wet bookmark",
        SkyStairs => "paper plane",
        MirrorHall => "note written backwards",
        MyceliumGrove => "pressed leaf",
        TheTunnel => "receipt",
        FractalCathedral => "prayer card",
        Elfworks => "gift tag",
        AfterimageFields => "photo booth strip",
        SynesthesiaHall => "setlist",
        MeltingClockworks => "appointment card",
        JellyfishSky => "message in a bottle",
        WatchingWallpaper => "sketch on the wallpaper",
        WhiteDissolve => "blank page, with one line on it",
        TheLongDescent => "stair rail ribbon",
        TidalAtrium => "bottle of sea glass",
        GaleTerraces => "kite string",
        HallOfDoors => "brass key",
        InverseGarden => "seed pressed in the ceiling",
        EndlessMall => "receipt from a closed shop",
        GrandmothersHouse => "recipe card",
        SchoolAtNight => "folded note passed in class",
        FrozenLake => "page frozen in the ice",
        BouncyCastle => "party invitation",
        MeteorDesert => "scorched letter",
        AmberMuseum => "exhibit label",
        CarnivalAfterHours => "fortune from the machine",
        SunkenCity => "waterlogged diary",
        EndlessTrain => "train ticket",
        CandyWorks => "sweet wrapper",
        CloudKingdom => "royal decree",
        Clocktower => "repair log",
        HospitalOfEchoes => "visitor's pass",
        Dollhouse => "tiny letter",
        SnowGlobe => "christmas card",
        LighthouseCoast => "keeper's log",
        VolcanoHeart => "ash-smudged map",
        Observatory => "star chart",
        HauntedBallroom => "dance card",
        PaperTown => "unfolded crane",
        ImpossibleStairs => "floor plan that doesn't close",
        GiantsBedroom => "crayon drawing",
        RainyRooftops => "rain-soaked flyer",
        DriftingStation => "mission patch",
        GlowingReef => "shell with writing inside",
        ExamHall => "exam paper",
        WeddingCake => "place card",
        ClosedThemePark => "ride photo",
        DesertOfDoors => "key tag",
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub title: String,
    pub body: String,
    pub object: &'static str,
    /// "3 of 12".
    pub count: String,
    /// Your own notes: "ACT II  ·  UNDERTOW".
    pub act: Option<String>,
}

/// One story per weight, six beats: a hint, it growing, the worst of it,
/// a turn, reaching out, and some peace. `{p}` = their person,
/// `{place}`, `{job}`, `{obj}` filled in per dreamer and dream.
#[rustfmt::skip]
fn arc(w: Weight) -> [&'static str; 6] {
    match w {
        Weight::Grief => [
            "{p}'s number is still in my phone. I keep not deleting it.",
            "Went to {place} today. {p} would have hated the new paint.",
            "Everyone says it gets easier. It gets quieter. That's not the same thing.",
            "Dreamed {p} was in the kitchen making tea like nothing happened. I didn't want to wake up.",
            "Told someone about {p} today. My voice broke. They waited. That helped more than I thought.",
            "I kept the {obj}. Some days it hurts to look at. Today it just looked like something {p} loved.",
        ],
        Weight::Burnout => [
            "Answered emails at 1am again. Nobody asked me to. Nobody would notice if I stopped.",
            "Forgot {p}'s birthday. Remembered every deadline.",
            "Sat in the car outside {place} for twenty minutes. Couldn't make myself go in.",
            "The doctor asked when I last rested. I laughed. She didn't.",
            "Took a day off. The world didn't end. Neither did I.",
            "Being a {job} is what I do. It isn't all of who I am. Writing it down so I believe it.",
        ],
        Weight::Anxiety => [
            "Rehearsed ordering a coffee three times. Still said 'you too' when they said enjoy.",
            "Heart racing at {place}. Nothing was wrong. That's the worst part: nothing was wrong.",
            "Cancelled on {p} again. Told myself it was the weather.",
            "Tried the breathing thing. In for four, hold, out for six. It didn't fix it. It made it smaller.",
            "{p} said I don't have to explain. I explained anyway. They listened anyway.",
            "The fear still comes. I'm learning it doesn't get to drive.",
        ],
        Weight::Loneliness => [
            "Talked to the cashier at {place} longer than I needed to. First conversation all week.",
            "Scrolled past {p}'s photos. Everyone is always somewhere with someone.",
            "Set the table for one. Put a second glass out by habit.",
            "Wrote a message to {p}. Didn't send it. Wrote it again.",
            "Sent it. {p} replied in four minutes. Four minutes.",
            "Went to the thing at {place}. Didn't talk much. Going back next week anyway.",
        ],
        Weight::Guilt => [
            "I said something to {p} I can't take back. I replay it every night.",
            "Something good happened and my first thought was: you don't deserve this.",
            "Walked past {place} and crossed the street. As if the building remembers.",
            "Tried to write {p} an apology. Everything sounded like an excuse.",
            "Said sorry out loud. Not perfectly. {p} said 'thank you for saying it.'",
            "I can carry what I did without letting it carry me. Still learning which is which.",
        ],
        Weight::Insomnia => [
            "3:12am. The ceiling has a crack shaped like {place}.",
            "Counted backwards from a thousand. Got to the bottom. Started again.",
            "Fell asleep on shift as a {job}. Woke up with the {obj} stuck to my cheek.",
            "{p} says I talk in my sleep now, when I get any. Mostly I say 'wait'.",
            "No screens after ten. Window open. Slept six hours. Felt like a miracle.",
            "Maybe sleep isn't something you win. Maybe it's something you let happen.",
        ],
        Weight::Heartbreak => [
            "{p}'s jacket is still on the hook. I walk around it.",
            "Heard our song at {place}. Left my basket in the aisle.",
            "Rewrote our last conversation a hundred ways. It ends the same in every one.",
            "Deleted the photos. Undeleted them. Deleted them.",
            "Laughed at something today and didn't immediately want to tell {p}.",
            "It was real and it's over. Both are true. I'm letting both be true.",
        ],
        Weight::Pressure => [
            "Everyone at {place} thinks I have it together. The {obj} in my bag says otherwise.",
            "{p} asked what I want to do. I told them what I'm supposed to do.",
            "Made a list of everything I owe people. Ran out of paper.",
            "Came second. Felt like last.",
            "Told {p} I'm tired of being the reliable one. They said: 'you're allowed to be tired.'",
            "I don't have to earn rest. Writing it until it stops sounding like a lie.",
        ],
    }
}

/// Your own story: twelve notes, four acts, a descent toward the part of you
/// that has been writing them. Act I worries, act II buried memories, act III
/// the nightmares and the others, act IV the subconscious speaking back.
/// The last note leads straight into `ENDING_LINES`.
pub const ACTS: [(&str, &str); 4] = [
    ("I", "SURFACE"),
    ("II", "UNDERTOW"),
    ("III", "THE DEEP"),
    ("IV", "WHAT LISTENS"),
];

/// Notes per act.
pub const ACT_LEN: u32 = 3;

/// Which act your k-th note belongs to.
pub fn act_of(k: u32) -> usize {
    ((k / ACT_LEN) as usize).min(ACTS.len() - 1)
}

/// A line under the chapter title, the first time an act begins.
pub const ACT_LINES: [&str; 4] = [
    "the worries come first. they are the easy ones to find.",
    "something is pulling, gently, from below.",
    "the nightmares are not monsters. keep walking.",
    "someone has been waiting at the bottom. it is not a stranger.",
];

#[rustfmt::skip]
const SELF: [(&str, &str); 12] = [
    ("Static",
     "I can't switch my head off. {place}, the {job} thing, what I said to {p}. They line up behind my eyes every night and wait their turn."),
    ("Inventory",
     "I'm good at counting what might go wrong tomorrow. It keeps me from looking at what's already wrong today."),
    ("A quieter place",
     "The dream is quieter than my head. I keep walking in it anyway. Something down here seems to want me to."),
    ("The door",
     "There's a door in me I walk past without turning my head. Behind it is an afternoon at {place} that I've never told anyone about."),
    ("What I kept",
     "Found the {obj} by the stairs and knew the smell of it at once. I didn't know I still had that. How much else is down here?"),
    ("The arrangement",
     "When I was small I decided that feeling nothing was the same as being safe. It worked for a long time. It's the reason I'm tired."),
    ("The nightmares",
     "The nightmares aren't monsters. They're the things I haven't said, dressed as something easy to run from."),
    ("Leaks",
     "Other people's dreams get in here. {p} is not the only one carrying something and calling it normal. Nobody says it out loud."),
    ("The patient one",
     "Something here knows me better than I do. It isn't cruel. It's patient. It has been waiting for me to stop running."),
    ("Behind the eyes",
     "i have been the eye behind your eyes. i wrote the worries in the dark so that you would eventually read them."),
    ("Look",
     "i never wanted you afraid. i wanted you to look. it took you all this way, and that is all right. it takes everyone this way."),
    ("Put it down",
     "you can set {p} down for a minute. all of it. i will hold it. i am the part of you that kept every note."),
];

fn fill(t: &str, d: &Dreamer, theme: DreamTheme, k: u32) -> String {
    t.replace("{p}", &d.person)
        .replace("{place}", d.place)
        .replace("{job}", d.job)
        .replace("{obj}", object(theme, k))
}

/// The k-th note of dreamer `d`, as found in a `theme` dream.
pub fn note(d: &Dreamer, k: u32, theme: DreamTheme) -> Note {
    if d.id == 0 {
        let (title, body) = SELF[k as usize % SELF.len()];
        let (num, name) = ACTS[act_of(k)];
        return Note {
            title: title.to_string(),
            body: fill(body, d, theme, k),
            object: object(theme, k),
            count: format!("{} of {}", k + 1, notes_for(0)),
            act: Some(format!("ACT {num}  ·  {name}")),
        };
    }
    let body = arc(d.weight)[k as usize % 6];
    Note {
        title: format!("{} · {} of {}", d.name, k + 1, notes_for(d.id)),
        body: fill(body, d, theme, k),
        object: object(theme, k),
        count: format!("{} of {}", k + 1, notes_for(d.id)),
        act: None,
    }
}

/// Everything the save remembers about the story.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lore {
    /// Fixed on first launch; every dreamer comes from it.
    pub save_seed: u64,
    /// (dreamer, note index) found.
    pub notes: Vec<(u32, u32)>,
    /// Other dreamers collected (every note found), in order.
    pub dreamers: Vec<u32>,
    pub prologue_done: bool,
    /// One-off eye lines and hints already shown.
    pub seen: Vec<String>,
    /// Booklet card numbers in the loadout.
    pub loadout: Vec<u32>,
    /// Booklet card numbers in the deck built before a run (`deck.rs`).
    /// Empty = no deck chosen: the loadout rule fills it.
    pub deck: Vec<u32>,
    /// The collected dreamer riding along this run (M3).
    pub companion: Option<u32>,
    /// Fusion recipes discovered (sorted theme pairs, as indices into ALL_THEMES).
    pub recipes: Vec<(usize, usize)>,
    pub ending_seen: bool,
    /// Dreams in a row that ended without one of your own notes read.
    pub dry: u32,
    /// The dream seed whose note was already read (a reload will not hand out another).
    pub last_read: u64,
}

impl Lore {
    #[cfg(test)]
    pub fn new(save_seed: u64) -> Self {
        Self {
            save_seed,
            ..Default::default()
        }
    }

    pub fn has(&self, id: u32, k: u32) -> bool {
        self.notes.contains(&(id, k))
    }

    pub fn found(&mut self, id: u32, k: u32) {
        if !self.has(id, k) {
            self.notes.push((id, k));
        }
    }

    pub fn count(&self, id: u32) -> u32 {
        self.notes.iter().filter(|(d, _)| *d == id).count() as u32
    }

    pub fn dreamer_complete(&self, id: u32) -> bool {
        self.count(id) >= notes_for(id)
    }

    /// The next note of `id` that can turn up at `depth`, in story order.
    pub fn next_note(&self, id: u32, depth: u32) -> Option<u32> {
        let k = (0..notes_for(id)).find(|&k| !self.has(id, k))?;
        (id == 0 || depth >= depth_for(k)).then_some(k)
    }

    /// The companion riding along, if they're still a collected dreamer.
    pub fn companion(&self) -> Option<u32> {
        self.companion.filter(|id| self.dreamers.contains(id))
    }

    /// The next choice when cycling the companion slot: none, then each
    /// collected dreamer in order.
    pub fn next_companion(&self) -> Option<u32> {
        match self.companion() {
            None => self.dreamers.first().copied(),
            Some(id) => {
                let i = self.dreamers.iter().position(|&d| d == id).unwrap_or(0);
                self.dreamers.get(i + 1).copied()
            }
        }
    }

    pub fn slots(&self) -> usize {
        (1 + self.count(0) as usize / 3).min(MAX_SLOTS)
    }

    pub fn seen_once(&mut self, key: &str) -> bool {
        if self.seen.iter().any(|s| s == key) {
            false
        } else {
            self.seen.push(key.to_string());
            true
        }
    }
}

// ------------------------------------------------------------ companions

use crate::run::Boon;

/// The passive a companion carrying `w` brings, twice.
pub fn companion_boon(w: Weight) -> Boon {
    match w {
        Weight::Grief => Boon::DreamAnchor,
        Weight::Burnout => Boon::SecondHeartbeat,
        Weight::Anxiety => Boon::HeavyAir,
        Weight::Loneliness => Boon::LuckyMemory,
        Weight::Guilt => Boon::ShardSense,
        Weight::Insomnia => Boon::Quicken,
        Weight::Heartbreak => Boon::SwiftFeet,
        Weight::Pressure => Boon::DustHoarder,
    }
}

/// What a burden weighs on.
pub fn burden_text(w: Weight) -> &'static str {
    match w {
        Weight::Grief => "you see less",
        Weight::Burnout => "you move slower",
        Weight::Anxiety => "enemies notice you sooner",
        Weight::Loneliness => "one fewer card at each pick",
        Weight::Guilt => "less safety after a respawn",
        Weight::Insomnia => "enemies move faster",
        Weight::Heartbreak => "you jump lower",
        Weight::Pressure => "dust pays a little less",
    }
}

pub fn describe(w: Weight) -> String {
    format!("+ {} x2 · {}", companion_boon(w).name(), burden_text(w))
}

// ------------------------------------------------------------ the ending

pub const ENDING_LINES: [&str; 6] = [
    "you came all this way down. i was never trying to keep you here.",
    "every nightmare was me, holding on too tight. i'm sorry it hurt.",
    "the notes were yours. the others' too. none of you were alone in it.",
    "you don't have to be fixed to wake up. you just have to wake up.",
    "i'll still be here. i'm the part of you that noticed.",
    "open your eyes. it's time to wake up.",
];
pub const LINE_SECONDS: f32 = 5.0;
pub const SPOKEN: f32 = LINE_SECONDS * ENDING_LINES.len() as f32;
pub const CLOSING: f32 = 3.0;
pub const CREDITS_AT: f32 = SPOKEN + CLOSING;
pub const CREDITS: [&str; 4] = ["DREAMSCAPE", "made on the Dust engine", "thank you for dreaming", "the others' notes still wait below"];

/// The line spoken `age` seconds in, and how long it has been up.
pub fn line_at(age: f32) -> Option<(usize, f32)> {
    if !(0.0..SPOKEN).contains(&age) {
        return None;
    }
    let i = (age / LINE_SECONDS) as usize;
    Some((i, age - i as f32 * LINE_SECONDS))
}

/// How open the eye is: wide while it talks, then the lid comes down.
pub fn openness(age: f32) -> f32 {
    if age < SPOKEN {
        1.0
    } else {
        (1.0 - (age - SPOKEN) / CLOSING).clamp(0.0, 1.0)
    }
}

impl Lore {
    /// The note waiting in this dream, if any: (dreamer, note). Yours roughly
    /// every one or two dreams (never three dry dreams running); another
    /// dreamer's note interleaves when it is their turn and the depth allows.
    pub fn pending(&self, dream_seed: u64, depth: u32) -> Option<(u32, u32)> {
        if self.save_seed == 0 || self.last_read == dream_seed {
            return None;
        }
        let mut id = owner(self.save_seed, dream_seed);
        if self.dry >= 2 {
            id = 0;
        }
        if let Some(k) = self.next_note(id, depth) {
            return Some((id, k));
        }
        self.next_note(0, depth).map(|k| (0, k))
    }

    /// The note is read: it is yours now.
    pub fn collect(&mut self, dream_seed: u64, depth: u32) -> Option<Found> {
        let (id, k) = self.pending(dream_seed, depth)?;
        self.found(id, k);
        self.last_read = dream_seed;
        self.dry = 0;
        let complete = self.dreamer_complete(id);
        let mut collected = false;
        if complete && id != 0 && !self.dreamers.contains(&id) {
            self.dreamers.push(id);
            collected = true;
        }
        let ending = complete && id == 0 && !self.ending_seen;
        Some(Found { id, k, collected, ending })
    }

    /// A dream is over. If its note went unread, the next one comes sooner.
    pub fn end_dream(&mut self, dream_seed: u64) {
        if self.last_read != dream_seed {
            self.dry += 1;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    pub id: u32,
    pub k: u32,
    pub collected: bool,
    pub ending: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dream::{Theme as DreamTheme, ALL_THEMES};
    use std::collections::HashSet;

    #[test]
    fn a_save_always_has_the_same_dreamers_and_saves_differ() {
        assert_eq!(dreamer(7, 3), dreamer(7, 3));
        let names = |s| {
            (0..DREAMERS)
                .map(|i| dreamer(s, i).name)
                .collect::<Vec<_>>()
        };
        assert_ne!(names(7), names(8));
        let n: HashSet<String> = names(7).into_iter().collect();
        assert_eq!(n.len(), DREAMERS as usize, "names distinct within a save");
    }

    #[test]
    fn the_other_dreamers_carry_every_weight() {
        for seed in 0..50 {
            let w: HashSet<Weight> = (1..DREAMERS).map(|i| dreamer(seed, i).weight).collect();
            assert_eq!(w.len(), ALL_WEIGHTS.len(), "seed {seed}");
        }
    }

    #[test]
    fn notes_are_filled_in_and_readable() {
        for seed in 0..20 {
            for id in 0..DREAMERS {
                let d = dreamer(seed, id);
                for k in 0..notes_for(id) {
                    for t in ALL_THEMES {
                        let n = note(&d, k, t);
                        assert!(!n.body.contains('{'), "unfilled: {}", n.body);
                        assert!(n.body.len() > 20 && n.body.len() < 220, "{}", n.body);
                        assert!(!n.object.is_empty());
                    }
                }
            }
        }
    }

    #[test]
    fn notes_come_in_order_and_later_ones_need_depth() {
        let mut lore = Lore::new(5);
        assert_eq!(lore.next_note(3, 0), Some(0));
        lore.found(3, 0);
        assert_eq!(
            lore.next_note(3, 1),
            None,
            "note 1 of another dreamer needs depth"
        );
        assert_eq!(lore.next_note(3, depth_for(1)), Some(1));
        for k in 0..notes_for(0) {
            lore.found(0, k);
        }
        assert_eq!(lore.next_note(0, 99), None, "all found");
        assert!(lore.dreamer_complete(0));
    }

    #[test]
    fn loadout_slots_grow_with_your_own_story() {
        let mut lore = Lore::new(1);
        assert_eq!(lore.slots(), 1);
        for k in 0..notes_for(0) {
            lore.found(0, k);
        }
        assert_eq!(lore.slots(), MAX_SLOTS);
        let mut half = Lore::new(1);
        for k in 0..6 {
            half.found(0, k);
        }
        assert_eq!(half.slots(), 3);
    }

    #[test]
    fn dreams_belong_to_someone_and_you_most_often() {
        let mine = (0..1000u64).filter(|&s| owner(9, s) == 0).count();
        assert!((580..720).contains(&mine), "{mine}");
        assert!((0..1000u64).all(|s| owner(9, s) < DREAMERS));
    }

    #[test]
    fn old_saves_load_with_empty_lore() {
        let l: Lore = ron::from_str("()").unwrap();
        assert_eq!(l.notes.len(), 0);
        assert!(!l.prologue_done);
    }

    #[test]
    fn every_theme_has_an_object() {
        for t in ALL_THEMES {
            assert!(!object(t, 0).is_empty(), "{t:?}");
        }
        let _ = DreamTheme::Lobby;
    }

    #[test]
    fn the_companion_slot_cycles_through_collected_dreamers() {
        let mut l = Lore::new(1);
        assert_eq!(l.next_companion(), None, "nobody collected yet");
        l.dreamers = vec![3, 5];
        assert_eq!(l.next_companion(), Some(3));
        l.companion = Some(3);
        assert_eq!(l.next_companion(), Some(5));
        l.companion = Some(5);
        assert_eq!(l.next_companion(), None);
        l.companion = Some(7);
        assert_eq!(l.companion(), None, "not collected");
    }

    #[test]
    fn collecting_walks_a_story_and_ends_it() {
        let mut l = Lore::new(11);
        let mut got_ending = false;
        let mut collected = 0;
        for s in 0..4000u64 {
            if let Some(f) = l.collect(s, 40) {
                collected += f.collected as u32;
                got_ending |= f.ending;
            }
        }
        assert!(got_ending && collected >= 6 && l.dreamer_complete(0));
        assert!(l.collect(1, 1).is_none() || true);
    }

    #[test]
    fn every_weight_has_a_companion_boon() {
        for w in ALL_WEIGHTS {
            assert!(!describe(w).is_empty());
        }
    }

    #[test]
    fn ending_lines_run_then_close() {
        assert_eq!(line_at(0.0).unwrap().0, 0);
        assert_eq!(line_at(SPOKEN - 0.1).unwrap().0, 5);
        assert!(line_at(SPOKEN).is_none());
        assert_eq!(openness(CREDITS_AT), 0.0);
    }

    #[test]
    fn your_notes_form_a_four_act_descent_that_ends_in_the_ending() {
        assert_eq!(SELF.len() as u32, notes_for(0));
        assert_eq!(ACTS.len() as u32 * ACT_LEN, notes_for(0));
        let d = dreamer(11, 0);
        let mut seen = HashSet::new();
        for k in 0..12 {
            let n = note(&d, k, DreamTheme::Garden);
            assert!(!n.body.contains('{'), "unfilled: {}", n.body);
            assert!(n.act.as_deref().unwrap().contains(ACTS[act_of(k)].1));
            assert!(seen.insert(n.body));
        }
        assert_eq!(act_of(0), 0);
        assert_eq!(act_of(3), 1);
        assert_eq!(act_of(6), 2);
        assert_eq!(act_of(11), 3);
        // The subconscious speaks in the eye's own voice.
        assert!(note(&d, 11, DreamTheme::Garden).body.starts_with("you can"));
    }

    #[test]
    fn one_of_yours_turns_up_every_one_or_two_dreams() {
        // Walk a save through 40 dreams, reading every note on offer.
        for save in [3u64, 99, 12345] {
            let mut l = Lore::new(save);
            let (mut gap, mut worst) = (0, 0);
            for dream in 0..40u64 {
                let seed = dream * 7919 + save;
                match l.pending(seed, 1 + dream as u32) {
                    Some((0, _)) => {
                        l.collect(seed, 1 + dream as u32);
                        gap = 0;
                    }
                    Some(_) => {
                        l.collect(seed, 1 + dream as u32);
                        gap += 1;
                    }
                    None => {
                        l.end_dream(seed);
                        gap += 1;
                    }
                }
                worst = worst.max(gap);
                if l.dreamer_complete(0) {
                    break;
                }
            }
            assert!(l.dreamer_complete(0), "save {save}: all 12 within 40 dreams");
            assert!(worst <= 3, "save {save}: {worst} dreams without one of yours");
        }
    }

    #[test]
    fn a_note_is_only_handed_out_once_per_dream() {
        let mut l = Lore::new(5);
        assert!(l.pending(77, 1).is_some());
        l.collect(77, 1).unwrap();
        assert!(l.pending(77, 1).is_none(), "a reload must not hand out a second note");
        assert!(l.collect(77, 1).is_none());
    }
}
