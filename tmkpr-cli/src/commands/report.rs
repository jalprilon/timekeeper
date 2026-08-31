use anyhow::Result;
use chrono::{Datelike, Duration, Local, NaiveDate};
use tmkpr_lib::nlp::{parse_datetime_now, TimeFormat};
use tmkpr_lib::service::{EntryService, ProjectService};
use tmkpr_lib::storage::Storage;

use crate::cli::ReportArgs;
use crate::output::{self, ProjectIndex};

pub fn run(
    args: ReportArgs,
    storage: &dyn Storage,
    user_id: &str,
    time_fmt: TimeFormat,
    format: &str,
    color: bool,
) -> Result<()> {
    let svc = EntryService::new(storage, user_id);

    if args.daily {
        let today = Local::now().date_naive();
        let parse_date = |value: Option<&str>| -> Result<Option<NaiveDate>> {
            value
                .map(|s| {
                    NaiveDate::parse_from_str(s, "%Y-%m-%d")
                        .map_err(|_| anyhow::anyhow!("invalid date '{}'; expected YYYY-MM-DD", s))
                })
                .transpose()
        };
        let from_arg = parse_date(args.from.as_deref())?;
        let until_arg = parse_date(args.until.as_deref())?;
        if from_arg.is_some_and(|d| d > today) || until_arg.is_some_and(|d| d > today) {
            return Err(anyhow::anyhow!("report date cannot be in the future"));
        }
        let from = match (from_arg, until_arg) {
            (Some(from), _) => from,
            (None, Some(until)) => {
                until - Duration::days((until.weekday().num_days_from_monday()) as i64)
            }
            (None, None) => today - Duration::days(today.weekday().num_days_from_monday() as i64),
        };
        let until = match until_arg {
            Some(until) => until,
            None => today + Duration::days(1),
        };
        if until <= from {
            return Err(anyhow::anyhow!("--until must be after --from"));
        }
        let days = svc.daily_report(
            from,
            until,
            args.project.as_deref(),
            args.tag,
            chrono::Utc::now(),
        )?;
        output::print_daily_report(&days, format, color);
        return Ok(());
    }

    if args.week.is_some() || args.wweek {
        let week_str = args.week.as_deref().unwrap_or("current");
        let now = chrono::Local::now();
        let iso = now.iso_week();
        let year = args.year.unwrap_or_else(|| iso.year());
        let (year, week) = if week_str == "current" {
            (year, iso.week())
        } else {
            let w: u32 = week_str
                .parse()
                .map_err(|_| anyhow::anyhow!("invalid week number: {}", week_str))?;
            (year, w)
        };
        let week_report = svc.week_report(year, week, args.wweek, args.tag)?;
        output::print_week_report(&week_report, format);
        return Ok(());
    }

    let from = args
        .from
        .as_deref()
        .map(|s| parse_datetime_now(s, time_fmt))
        .transpose()?;
    let until = args
        .until
        .as_deref()
        .map(|s| parse_datetime_now(s, time_fmt))
        .transpose()?;

    let report = svc.report(from, until, args.project.as_deref(), args.tag)?;

    let proj_svc = ProjectService::new(storage, user_id);
    let projects = proj_svc.list(false)?;
    let project_index = ProjectIndex(projects);

    output::print_report(&report, &project_index, format, color);
    Ok(())
}
