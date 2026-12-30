// playtest - bots that play the game on a simulated clock, to look for bugs & see how hard it is.
// They're ordinary code, with no AI. Each runs as its own task and sends what it finds to Report.

mod hunters;
mod players;
mod report;
mod table;

use report::Report;

use tokio::sync::mpsc;

use std::error::Error;

const FINDING_CHANNEL_CAPACITY: usize = 100;

// play the whole test, or just the bug hunter's game with one seed, and print a report
pub async fn run(seed: Option<&str>) -> Result<(), Box<dyn Error>> {
    if let Some(seed) = seed {
        let seed = seed
            .parse()
            .map_err(|_| format!("'{seed}' isn't a seed from a play test report"))?;
        println!("{}", hunters::replay(seed).await);
        return Ok(());
    }

    let (finding_tx, finding_rx) = mpsc::channel(FINDING_CHANNEL_CAPACITY);
    let report = tokio::spawn(Report::new(finding_rx).run());
    let hunters = tokio::spawn(hunters::run(finding_tx.clone()));
    let players = tokio::spawn(players::run(finding_tx));
    hunters.await?;
    players.await?;
    println!("{}", report.await?);
    Ok(())
}
