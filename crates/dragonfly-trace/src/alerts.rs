//! Alerts: the numbers behind a finding, its checks in sentences, and everything that is needed to compute it again.

use dragonfly_core::{
    AlertKind, Basis, Check, ContentHash, Country, EvasionAlert, HsRevision, Maybe, Month, Period, Provenance, ShockId,
    Side, Strength, TradeSeries,
};
use serde_json::Value;

use crate::field::Way;
use crate::mirror::Mirror;
use crate::say::{count, deviations, list, percent, usd, weight};
use crate::surge::{Change, THRESHOLD};

/// What an alert says beside the numbers that follow from its basis.
#[derive(Clone, Debug)]
pub struct Context {
    pub shock_id: Option<ShockId>,
    pub revision: HsRevision,
    pub origin: Country,
    pub destination: Country,
    /// `None` for a gap between the two countries themselves.
    pub intermediary: Option<Country>,
    pub tested: u32,
    /// How many alerts of a strength chance alone would give.
    pub by_chance: Maybe<[f64; 3]>,
    pub first_seen: Maybe<Month>,
    pub notes: Vec<String>,
    pub sources: Vec<Provenance>,
}

impl Context {
    fn expected(&self, strength: Strength) -> Maybe<f64> {
        self.by_chance.clone().map(|by| by[strength as usize])
    }

    fn alert(self, kind: AlertKind, strength: Strength, checks: Vec<Check>, basis: Basis) -> EvasionAlert {
        EvasionAlert {
            alert_id: self.id(kind, &basis),
            kind,
            hs_code: basis.series[0].hs_code,
            hs_revision: self.revision,
            origin: self.origin,
            destination: self.destination,
            intermediary_country: self.intermediary,
            period: basis.judged,
            mirror_gap_usd: Maybe::unknown(""),
            z_score_vs_baseline: Maybe::unknown(""),
            rerouting_absorption_ratio: Maybe::unknown(""),
            absorption_range: Maybe::unknown(""),
            strength,
            checks,
            tested: self.tested,
            expected_by_chance: self.expected(strength),
            basis,
            shock_id: self.shock_id,
            first_seen: self.first_seen,
            notes: self.notes,
            sources: self.sources,
        }
    }

    /// Names what it is about, and changes with every number that it was computed from.
    fn id(&self, kind: AlertKind, basis: &Basis) -> String {
        let what = if kind == AlertKind::IntermediarySurge { "surge" } else { "gap" };
        let through = self.intermediary.map(|c| format!("_{c}")).unwrap_or_default();
        let input = serde_json::json!([self.shock_id, self.revision, basis]).to_string();
        let hash = ContentHash::of(input.as_bytes()).to_string();
        let good = basis.series[0].hs_code;
        let id = format!("alr_{what}_{good}_{}{through}_{}_{}", self.origin, self.destination, &hash[..8]);
        id.to_ascii_lowercase()
    }
}

fn check(name: &str, passed: Result<bool, String>, detail: String) -> Check {
    Check { name: name.into(), passed: passed.map_or_else(Maybe::unknown, Maybe::Known), detail }
}

fn a_month(c: &Change) -> String {
    format!("from {} to {} a month", usd(c.before), usd(c.after))
}

/// Which months of a series nobody knows. One of the baseline could have been the highest of all.
fn left_out(series: &TradeSeries, baseline: Period, judged: Period) -> Option<String> {
    let used = series.months.iter().filter(|m| baseline.contains(m.month) || judged.contains(m.month));
    let unknown: Vec<Month> = used.filter(|m| m.usd.known().is_none()).map(|m| m.month).collect();
    (!unknown.is_empty()).then(|| {
        let (are, them) = if unknown.len() == 1 { ("is", "it") } else { ("are", "them") };
        format!(
            "{series}: {} {are} not known. This was computed without {them}, and what was traded then could change it.",
            list(&unknown, 6)
        )
    })
}

/// An alert about a third country. An error if its basis does not flag the country at all.
pub fn surge(context: Context, basis: Basis) -> Result<EvasionAlert, String> {
    let [direct, first, own, theirs, mirrored] = &basis.series[..] else {
        return Err("a surge is computed from five series".into());
    };
    let country = context.intermediary.ok_or("a surge has an intermediary")?;
    let others = *basis.others.known().ok_or("a surge is compared with all other third countries")?;
    let (baseline, judged) = (basis.baseline, basis.judged);
    let way =
        Way { country, first: first.clone(), second: [own.clone(), theirs.clone()], first_mirrored: mirrored.clone() };
    let change = Change::of_usd(direct, baseline, judged)?;
    let f = way
        .judge(&change, Change::of_usd(first, baseline, judged)?, (others.before, others.after), baseline, judged)
        .ok_or("nothing is unusual in these numbers")?;
    let (c, l) = (&f.checks, &f.legs);
    let (origin, destination) = (context.origin, context.destination);
    let drop = -change.rise();
    let checks = vec![
        check(
            "direct_drop",
            Ok(c.direct_drop == Some(true)),
            format!(
                "The direct trade went {}. A difference of {} would still be usual.",
                a_month(&change),
                usd(change.usual())
            ),
        ),
        check(
            "lasting",
            c.lasting.ok_or("fewer than three judged months cannot show whether it lasts".into()),
            format!(
                "{} of {} lie above the highest month of the baseline, {}.",
                l.first.above,
                count(l.first.judged, "judged month", "judged months"),
                usd(l.first.highest)
            ),
        ),
        check(
            "season",
            c.season.ok_or("some of the judged months have no counterpart in the baseline".into()),
            match l.first.season {
                Some(s) => format!("In the same months of the baseline it was {} a month.", usd(s)),
                None => "What is usual at this time of the year is not known.".into(),
            },
        ),
        check(
            "weight",
            match (&l.weight, c.weight) {
                (Err(why), _) => Err(why.clone()),
                (_, passed) => Ok(passed == Some(true)),
            },
            match &l.weight {
                Ok(w) => format!("The weight went from {} to {} a month.", weight(w.before), weight(w.after)),
                Err(_) => "Whether there are more goods or only dearer ones is not known.".into(),
            },
        ),
        check(
            "size",
            Ok(c.size == Some(true)),
            format!("The rise of {} a month is {} of what the direct trade has lost.", usd(l.first.rise()), {
                percent(l.first.rise() / drop)
            }),
        ),
        check(
            "other_countries",
            c.others.ok_or("all other third countries got nothing in the baseline".into()),
            format!(
                "All other third countries together went from {} to {} a month.",
                usd(others.before),
                usd(others.after)
            ),
        ),
        check(
            "second_leg",
            match (&l.second, c.second_leg) {
                (Err(why), _) => Err(why.clone()),
                (Ok(_), None) => Err(format!(
                    "little was reported, but goods go from {country} to {destination} without a customs declaration, so \
                     this does not show that they stayed"
                )),
                (_, passed) => Ok(passed == Some(true)),
            },
            match (&l.second, f.second) {
                (Ok(s), Some(Side::Importer)) => {
                    format!("What {destination} says it bought in {country} went {}.", a_month(s))
                }
                (Ok(s), _) => format!("What {country} says it sold to {destination} went {}.", a_month(s)),
                (Err(_), _) => format!("What {country} sent on to {destination} is not known."),
            },
        ),
    ];
    let [sent, arrived] = if first.side == Side::Exporter { [first, mirrored] } else { [mirrored, first] };
    let gap = match basis.freight.known() {
        Some(freight) => Mirror::of(sent, arrived, baseline, judged, *freight).map(|m| m.gap),
        None => Err("freight is not known".into()),
    };
    let onward = match f.second {
        Some(Side::Exporter) => Some(own),
        Some(Side::Importer) => Some(theirs),
        None => None,
    };
    let mut notes: Vec<String> = [Some(direct), Some(first), onward]
        .into_iter()
        .flatten()
        .filter_map(|s| left_out(s, baseline, judged))
        .collect();
    if f.second == Some(Side::Importer) {
        notes.push(format!(
            "What {country} sold to {destination} is not known from its own report, so it is what {destination} says it bought. \
             Importers go by the country of origin: what {country} only passed on may stand under {origin} there."
        ));
    }
    let what = if l.first.highest > 0.0 { "the same" } else { "nothing" };
    let z =
        l.first.z().ok_or_else(|| format!("{country} got {what} in every month of the baseline: it has no deviation"));
    let strength = c.strength();
    let mut alert = context.alert(AlertKind::IntermediarySurge, strength, checks, basis);
    alert.mirror_gap_usd = known(gap);
    alert.z_score_vs_baseline = known(z);
    alert.rerouting_absorption_ratio = Maybe::Known(f.absorption.central);
    alert.absorption_range = Maybe::Known(f.absorption);
    notes.append(&mut alert.notes);
    alert.notes = notes;
    Ok(alert)
}

fn known<T>(r: Result<T, String>) -> Maybe<T> {
    r.map_or_else(Maybe::unknown, Maybe::Known)
}

/// An alert about two reports of the same trade. An error if freight can explain the difference in most months.
pub fn gap(context: Context, basis: Basis) -> Result<EvasionAlert, String> {
    let [sent, arrived] = &basis.series[..] else {
        return Err("a mirror gap is computed from two series".into());
    };
    let freight = *basis.freight.known().ok_or("freight is not known")?;
    let m = Mirror::of(sent, arrived, basis.baseline, basis.judged, freight)?;
    if !m.is_flagged() {
        return Err(
            "freight can explain the difference, or it does not last, or it is less than 1,000 dollars a month".into(),
        );
    }
    let checks = gap_checks(&m, sent, arrived);
    let strength = m.checks().strength();
    let mut notes = innocent(&m, sent, arrived);
    notes.extend([sent, arrived].into_iter().filter_map(|s| left_out(s, basis.baseline, basis.judged)));
    let mut alert = context.alert(AlertKind::MirrorGap, strength, checks, basis);
    alert.mirror_gap_usd = Maybe::Known(m.gap);
    alert.z_score_vs_baseline = m.z.clone();
    let none = "a gap does not tell what became of the direct trade";
    alert.rerouting_absorption_ratio = Maybe::unknown(none);
    alert.absorption_range = Maybe::unknown(none);
    notes.append(&mut alert.notes);
    alert.notes = notes;
    Ok(alert)
}

/// The answers to the questions that are put to a gap, in sentences.
pub fn gap_checks(m: &Mirror, sent: &TradeSeries, arrived: &TradeSeries) -> Vec<Check> {
    let c = m.checks();
    let share = |s: f64| {
        if s >= 0.0 {
            format!("{} of what {} says it has sent did not arrive.", percent(s), sent.reporter)
        } else {
            format!("{} of what {} says has arrived was not sent.", percent(-s), arrived.reporter)
        }
    };
    vec![
        check(
            "lasting",
            Ok(c.lasting),
            format!("In {} in a row freight cannot explain it.", count(m.run, "month", "months")),
        ),
        check(
            "travel_time",
            c.lag.ok_or("too few months are known from both sides".into()),
            "Compared as if the goods had been on their way for none, one and two months.".into(),
        ),
        check("size", Ok(c.size), share(m.size)),
        check(
            "weight",
            c.weight.ok_or("a weight is missing, or estimated from the value".into()),
            m.weight.map_or_else(|| "The weights cannot be compared.".into(), |w| format!("By weight: {}", share(w))),
        ),
        check(
            "unusual",
            c.unusual.ok_or_else(|| m.z.why().unwrap_or("it is not known").into()),
            match m.z.known() {
                Some(z) => format!("It is {} away from the gap that the two had in the baseline.", deviations(z.abs())),
                None if c.unusual.is_some() => "The gap was the same in every month of the baseline.".into(),
                None => "Which gap is usual between the two is not known.".into(),
            },
        ),
    ]
}

/// What can lie behind a gap without anybody having hidden anything, as far as the numbers do not exclude it.
pub fn innocent(m: &Mirror, sent: &TradeSeries, arrived: &TradeSeries) -> Vec<String> {
    let (a, b) = (sent.reporter, arrived.reporter);
    let c = m.checks();
    let mut out = Vec::new();
    if m.gap.central >= 0.0 {
        out.push(format!(
            "The goods may have been sold on the way, or only have passed through {b}: then {b} does not count them."
        ));
    } else {
        out.push(format!(
            "Importers go by the country of origin: {b} counts goods of {a} too that a third country has sent."
        ));
    }
    out.push(format!("{a} and {b} may have put the goods under different codes, or keep a part of the trade secret."));
    if c.weight != Some(true) {
        out.push(
            "The two may value the same goods differently: the weights do not show a gap, or are not known.".into(),
        );
    }
    if c.lag != Some(true) {
        out.push("The goods may still have been on their way.".into());
    }
    out
}

/// Computes an alert again from its own basis, without a source, a store or a network, and says what comes out differently.
/// How many countries were tested, what chance would give and since when it was seen are not in there.
pub fn differences(alert: &EvasionAlert) -> Vec<String> {
    if alert.basis.threshold != THRESHOLD || alert.basis.series.iter().any(|s| !s.is_sound()) {
        return vec!["basis: another threshold, or a series that is not sound".into()];
    }
    let context = Context {
        shock_id: alert.shock_id.clone(),
        revision: alert.hs_revision,
        origin: alert.origin,
        destination: alert.destination,
        intermediary: alert.intermediary_country,
        tested: alert.tested,
        by_chance: alert.expected_by_chance.clone().map(|n| [n; 3]),
        first_seen: alert.first_seen.clone(),
        notes: vec![],
        sources: alert.sources.clone(),
    };
    let again = match alert.kind {
        AlertKind::IntermediarySurge => surge(context, alert.basis.clone()),
        AlertKind::MirrorGap => gap(context, alert.basis.clone()),
    };
    let again = match again {
        Ok(a) => a,
        Err(why) => return vec![why],
    };
    let json = |a: &EvasionAlert| serde_json::to_value(a).unwrap_or(Value::Null);
    let (was, is) = (json(alert), json(&again));
    let mut out = Vec::new();
    for (key, before) in was.as_object().into_iter().flatten() {
        // Whoever searched may have added notes of his own.
        if key != "notes" && !alike(before, &is[key]) {
            out.push(format!("{key}: {before} was written, and {} comes out", is[key]));
        }
    }
    out
}

/// Equal, but for the last digits that a number may lose on its way through a text.
fn alike(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap_or(f64::NAN), y.as_f64().unwrap_or(f64::NAN));
            (x - y).abs() <= 1e-9 * x.abs().max(y.abs())
        }
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(a, b)| alike(a, b)),
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, a)| y.get(k).is_some_and(|b| alike(a, b)))
        }
        _ => a == b,
    }
}
