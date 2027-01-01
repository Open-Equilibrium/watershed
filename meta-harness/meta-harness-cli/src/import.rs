use std::io::{self, Write};

pub(crate) async fn run(host: &meta_harness_core::remote::Host) -> Result<(), String> {
    let folder = std::env::home_dir().ok_or("The home folder is unknown.")?;
    let base = host.config().await?;
    let submission = meta_harness_core::review_import(&folder, &base, |message| {
        let mut out = io::stdout().lock();
        write!(out, "{message}")
            .and_then(|()| out.flush())
            .map_err(|e| e.to_string())?;
        let mut answer = String::new();
        io::stdin()
            .read_line(&mut answer)
            .map_err(|e| e.to_string())?;
        Ok(answer.trim().to_owned())
    })?;
    if let Some(submission) = submission {
        if host.config().await? != base {
            return Err("The configuration changed. Review it again.".to_owned());
        }
        let number = host
            .submit_config("Import personal configuration", &submission)
            .await?;
        println!(
            "Proposal {number} awaits review. See meta config pending. After review, use meta config approve {number} or meta config reject {number}."
        );
    } else {
        println!("No proposal created.");
    }
    Ok(())
}
