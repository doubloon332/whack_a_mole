// Thoughts - what's on the gardener's mind, and how far gone he is

use rand::random_range;
use rand::seq::IteratorRandom;

use std::ops::RangeInclusive;
use std::time::Duration;

// ---- Settings to tune by playing ----

// how far gone he is runs from 1 (mild) to 10 (unhinged), the same scale as the thoughts' ratings
const DECLINE_AT_LEVEL_1: f32 = 2.0;
const DECLINE_PER_LEVEL: f32 = 2.0;
const DECLINE_PER_MINUTE: f32 = 0.0; // for time spent in the level; 0.0 turns this off

// he has thoughts rated up to how far gone he is, and down to this much milder
const MILDER_THOUGHTS: f32 = 3.0;

// time between thoughts, picked at random every time
const THOUGHT_GAP: RangeInclusive<Duration> = Duration::from_secs(7)..=Duration::from_secs(14);

// ---- The thoughts, rated from 1 (mild) to 10 (unhinged) ----
//
// To add one, put (rating, "words") anywhere in the list. To re-rate one, change its number.
// Keep them to 85 characters or fewer, which is about 4 lines of the Journal.
// Very dark is fine, but: no harm to children, no sexual crimes, no prejudice about any group,
// and he only ever threatens objects, never a person.
#[rustfmt::skip] // keep each thought on one line
const THOUGHTS: &[(u8, &str)] = &[
    // 1: perfectly ordinary
    (1, "Bread's gone up again. It was only bread to begin with."),
    (1, "Good strong cup of tea. No complaints. Bit hot."),
    (1, "Bus was early. Nobody wants that."),
    (1, "Tinned hot dogs. Eight for 90p. Not a vitamin in them, mind."),
    (1, "Left knee's bad. Right knee's heard about it and wants the same."),
    (1, "Watched a programme about canals. Long, canals."),
    (1, "New slippers. Too much grip. I'm having to plan ahead."),
    // 2: ordinary, but he's given it a lot of thought
    (2, "Paid a quid for a carrier bag. I've been using it for best."),
    (2, "Had a parmo in Stockton. Had to sit in the car for a bit after."),
    (2, "You can't get a decent bucket now. You can get a bucket."),
    (2, "Library's got a new chair. I've put my name down for it."),
    (2, "Soup for tea. Soup yesterday. I can see where this is going."),
    (2, "There's a lorry on our road called Denise. Very well turned out."),
    (2, "Half a biscuit's gone in the tea. I've left it. It made its choice."),
    // 3: odd opinions
    (3, "I don't trust a quiet fridge."),
    (3, "Had a satsuma with no segments. Just the one. Rang the shop."),
    (3, "Fold a towel wrong and it remembers."),
    (3, "I own eleven tape measures. They don't agree."),
    (3, "Bought a second-hand flask. Still had soup in it. Decent soup."),
    (3, "Somebody's returned my ladder. I've never had a ladder."),
    (3, "Pensioner's bus pass. Gets you to Redcar. Doesn't get you over it."),
    // 4: odd behaviour
    (4, "I've started saluting the big Tesco. It's only manners."),
    (4, "Shipping forecast said my name. Then Dogger. Then my name again."),
    (4, "Weighed my hat. Weighed it again after dinner. Heavier."),
    (4, "Ate a candle by mistake. Ate the second one to be polite."),
    (4, "Written to the council about the moon. Second class. No rush."),
    (4, "My good trousers went to a funeral without me."),
    (4, "Toaster only does the one side now. We've both said things."),
    // 5: the house has started joining in
    (5, "The spare room's got bigger. I've stopped feeding it."),
    (5, "The cardigan and I aren't speaking. It's got the car."),
    (5, "There's a wasp does my accounts. Bloody good on VAT."),
    (5, "I've shut the clocks in the oven. No heat. Just time to think."),
    (5, "Had my shadow valued. Forty quid. I was hoping for more."),
    (5, "The lamp post's moved closer. I've drawn round it this time."),
    (5, "Found a door behind the towels. Shut it again. Not my business."),
    // 6: he's joined in back
    (6, "The greenhouse has seen me naked and said nothing. Cold bastard."),
    (6, "Put the stapler on trial. Guilty. It had a very poor solicitor."),
    (6, "I'm fluent in gravel now. It's mostly complaints."),
    (6, "Swapped teeth with the piano. Neither of us can play now."),
    (6, "I've got two left hands this week. One of them's an arsehole."),
    (6, "I've eaten the instructions. Only I can build the wardrobe now."),
    (6, "Rang the speaking clock. It asked where I was."),
    // 7: something has been done to the furniture
    (7, "I've had the stairs put down. It was kinder."),
    (7, "My skeleton's gone part-time."),
    (7, "Drowned a deckchair at Saltburn. It folded. They all fold."),
    (7, "I've buried the radio. It's still doing the football."),
    (7, "The teapot's made a will. I'm in it twice."),
    (7, "There's a butcher's inside the wall. Closed Wednesdays."),
    (7, "Every fork in this house has been in my mouth. They compare notes."),
    // 8: he'd rather you didn't look in the garden
    (8, "The shed's asked for blood. I've offered it creosote."),
    (8, "Strangled the hosepipe. Took all afternoon. We were both crying."),
    (8, "There's a second Middlesbrough under this one. Cheaper parking."),
    (8, "My face is in for repair. Ready Thursday. This is a courtesy one."),
    (8, "The ironing board's under the patio. If you're asked, it's in Whitby."),
    (8, "I'm not hungry. The thing wearing my slippers is hungry."),
    (8, "Wardrobe's shed its skin. It was a smaller wardrobe all along."),
    // 9: confessions and announcements
    (9, "I'll kill again. Halfords car park, Thursday. The roof box knows why."),
    (9, "I've skinned the settee. I'm wearing it to the post office."),
    (9, "Took the wheelie bin up on the moors. Came home on my own."),
    (9, "I've warned the sea. If it comes in again, I'll finish it."),
    (9, "My blood's gone to gravy. Not even the good gravy."),
    (9, "The lawnmower's heart is in a biscuit tin. Still going."),
    (9, "Beheaded a mop at dawn. Its last word was 'Gary'."),
    // 10: gone
    (10, "THERE WAS NEVER A BUNGALOW. I AM THE BUNGALOW. WIPE YOUR FEET."),
    (10, "I'll kill again. Darlington, platform 2. That vending machine's had it."),
    (10, "I've eaten the sun. Mostly batter. Tell nobody. Bring vinegar."),
    (10, "The spoons have crowned me. The forks fled. THE FORKS WILL BURN."),
    (10, "I'm forty foot long now and I live in the pipes. Bin day's Monday."),
    (10, "I've murdered Tuesday. It's in the chest freezer, under the peas."),
    (10, "The wallpaper's finished reading me. It didn't care for the ending."),
];

// how far gone he is, on the same scale as the ratings
pub fn decline(level: u32, time_in_level: Duration) -> f32 {
    let levels_passed = level.saturating_sub(1) as f32;
    let minutes = time_in_level.as_secs_f32() / 60.0;
    let decline =
        DECLINE_AT_LEVEL_1 + levels_passed * DECLINE_PER_LEVEL + minutes * DECLINE_PER_MINUTE;
    decline.clamp(1.0, 10.0)
}

// a slightly irregular wait before his next thought
pub fn thought_gap() -> Duration {
    random_range(THOUGHT_GAP)
}

// how unhinged one of his thoughts is
pub fn rating(thought: &str) -> Option<u8> {
    let (rating, _) = THOUGHTS.iter().find(|(_, words)| *words == thought)?;
    Some(*rating)
}

// picks thoughts to suit how far gone he is, remembering which he's already had
#[derive(Debug, Default)]
pub struct Thoughts {
    had: Vec<usize>, // indexes into THOUGHTS, most recent last
}

impl Thoughts {
    // None only if the settings leave nothing suitable
    pub fn next(&mut self, decline: f32) -> Option<&'static str> {
        let suitable_ratings = decline - MILDER_THOUGHTS..=decline;
        let suitable: Vec<usize> = (0..THOUGHTS.len())
            .filter(|&i| suitable_ratings.contains(&f32::from(THOUGHTS[i].0)))
            .collect();

        // once he's had them all they can come round again, except the one he's just had
        if suitable.iter().all(|i| self.had.contains(i)) {
            let latest = self.had.last().copied();
            self.had
                .retain(|i| !suitable.contains(i) || Some(*i) == latest);
        }

        let chosen = suitable
            .into_iter()
            .filter(|i| !self.had.contains(i))
            .choose(&mut rand::rng())?;
        self.had.push(chosen);
        Some(THOUGHTS[chosen].1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    const MINUTE: Duration = Duration::from_secs(60);

    #[test]
    fn he_gets_worse_with_every_level_and_by_the_time_setting() {
        let start = decline(1, Duration::ZERO);

        assert!(decline(2, Duration::ZERO) > start);
        assert_eq!(decline(5, Duration::ZERO), 10.0);
        assert_eq!(decline(1, MINUTE), start + DECLINE_PER_MINUTE);
    }

    #[test]
    fn decline_stays_on_the_rating_scale() {
        assert!(decline(0, Duration::ZERO) >= 1.0);
        assert_eq!(decline(1000, MINUTE * 1000), 10.0);
    }

    #[test]
    fn thoughts_match_how_far_gone_he_is() {
        for level in 1..=12 {
            let decline = decline(level, Duration::ZERO);
            let mut thoughts = Thoughts::default();
            for _ in 0..100 {
                let rating = f32::from(rating(thoughts.next(decline).unwrap()).unwrap());
                assert!(rating <= decline, "rated {rating} at {decline}");
                assert!(
                    rating >= decline - MILDER_THOUGHTS,
                    "rated {rating} at {decline}"
                );
            }
        }
    }

    #[test]
    fn no_thought_repeats_until_the_suitable_ones_run_out() {
        let suitable = THOUGHTS.iter().filter(|(rating, _)| *rating <= 2).count();
        let mut thoughts = Thoughts::default();

        let had: Vec<_> = (0..suitable).map(|_| thoughts.next(2.0).unwrap()).collect();

        assert_eq!(had.iter().collect::<HashSet<_>>().len(), suitable);
        // then he starts again, but never with the one he's just had
        let mut last = had[suitable - 1];
        for _ in 0..suitable * 20 {
            let thought = thoughts.next(2.0).unwrap();
            assert_ne!(thought, last);
            last = thought;
        }
    }

    #[test]
    fn getting_worse_does_not_bring_back_thoughts_he_has_had() {
        let mut thoughts = Thoughts::default();
        let mut had = HashSet::new();

        for decline in [2.0, 3.0, 4.0] {
            for _ in 0..7 {
                let thought = thoughts.next(decline).unwrap();
                assert!(had.insert(thought), "repeated: {thought}");
            }
        }
    }

    #[test]
    fn gaps_between_thoughts_vary_within_the_setting() {
        let gaps: HashSet<Duration> = (0..50).map(|_| thought_gap()).collect();

        assert!(gaps.len() > 1);
        assert!(gaps.iter().all(|gap| THOUGHT_GAP.contains(gap)));
    }

    #[test]
    fn there_are_enough_thoughts_spread_evenly_over_the_scale() {
        assert!(THOUGHTS.len() >= 60);
        for rating in 1..=10 {
            let count = THOUGHTS.iter().filter(|(r, _)| *r == rating).count();
            assert!(count >= 5, "only {count} thoughts rated {rating}");
        }
        assert!(THOUGHTS.iter().all(|(r, _)| (1..=10).contains(r)));
        let unique: HashSet<_> = THOUGHTS.iter().map(|(_, thought)| thought).collect();
        assert_eq!(unique.len(), THOUGHTS.len());
    }

    #[test]
    fn thoughts_are_short_enough_for_the_journal() {
        for (_, thought) in THOUGHTS {
            assert!(thought.chars().count() <= 85, "too long: {thought}");
        }
    }
}
