//! Numbers printed in a source document, reproduced by the crate.
//!
//! Every test here asserts a value the document itself prints, and names the
//! document and the page or clause it is printed on. A test whose numbers were
//! chosen for this crate belongs in its area's module instead; the published
//! MiSpeL examples sit with the rest of the MiSpeL vectors in `eeg`, named
//! `published_*`.

use crate::support::ts;
use jiff::SignedDuration;
use jiff::civil::date;
use metering::dec;
use metering::vee::validation::{Grade, Rule, Rules, validate};
use metering::{DayBoundary, MeterInterval, ObisCode, QualityFlag, Resolution, Series};
use rust_decimal::Decimal;

/// EDI@Energy *Allgemeine Festlegungen* 6.1d, Kap. 3.1, p. 29: the only
/// `HHMM` values a spartenspezifische prozessuale Zeitangabe may carry —
/// *"sind an der Stelle, an der im DE2380 die Stunden und Minuten (HHMM)
/// angegeben werden, ausschließlich folgende Werte möglich"*:
///
/// | Sparte | MEZ | MESZ |
/// |---|---|---|
/// | Strom | `2300` (23:00 UTC = 00:00 MEZ) | `2200` (22:00 UTC = 00:00 MESZ) |
/// | Gas   | `0500` (05:00 UTC = 06:00 MEZ) | `0400` (04:00 UTC = 06:00 MESZ) |
///
/// Those four instants are exactly the start of a Strom day and a Gastag in
/// winter and in summer.
#[test]
fn day_starts_are_the_four_codings_of_the_allgemeine_festlegungen() {
    let start = |b: DayBoundary, d| b.day(d).unwrap().start();
    assert_eq!(
        start(DayBoundary::Strom, date(2026, 1, 15)),
        ts("2026-01-14T23:00Z"),
        "2300"
    );
    assert_eq!(
        start(DayBoundary::Strom, date(2026, 7, 15)),
        ts("2026-07-14T22:00Z"),
        "2200"
    );
    assert_eq!(
        start(DayBoundary::Gas, date(2026, 1, 15)),
        ts("2026-01-15T05:00Z"),
        "0500"
    );
    assert_eq!(
        start(DayBoundary::Gas, date(2026, 7, 15)),
        ts("2026-07-15T04:00Z"),
        "0400"
    );
}

/// *Allgemeine Festlegungen* 6.1d, Kap. 3.1, pp. 28–30: the worked examples.
///
/// - The Bilanzierungsmonat Juni 2021 covers 01.06.2021 00:00 to 01.07.2021
///   00:00 for Strom and 06:00 to 06:00 for Gas, gesetzliche deutsche Zeit.
/// - An Anmeldung zum 01.06.2021 is sent as 31.05.2021 22:00 UTC (Strom) and
///   01.06.2021 04:00 UTC (Gas).
/// - The befristete Anmeldung ends 30.11.2021, sent as `DTM+93:202111292300`
///   (Strom) and `DTM+93:202111300500` (Gas).
#[test]
fn the_worked_examples_of_kap_3_1() {
    let june = |b: DayBoundary| b.month(2021, 6).unwrap();
    assert_eq!(june(DayBoundary::Strom).start(), ts("2021-05-31T22:00Z"));
    assert_eq!(june(DayBoundary::Strom).end(), ts("2021-06-30T22:00Z"));
    assert_eq!(june(DayBoundary::Gas).start(), ts("2021-06-01T04:00Z"));
    assert_eq!(june(DayBoundary::Gas).end(), ts("2021-07-01T04:00Z"));

    let start = |b: DayBoundary, d| b.day(d).unwrap().start();
    assert_eq!(
        start(DayBoundary::Strom, date(2021, 11, 30)),
        ts("2021-11-29T23:00Z")
    );
    assert_eq!(
        start(DayBoundary::Gas, date(2021, 11, 30)),
        ts("2021-11-30T05:00Z")
    );
}

/// EDI@Energy *Codeliste der OBIS-Kennzahlen und Medien* 2.5c, § 2.1 (p. 7),
/// § 2.2 and § 2.3 (p. 8), against the predicates that read them.
#[test]
fn the_obis_value_groups_follow_the_codeliste() {
    // § 2.1: *"+ Bezug des Kunden aus dem Netz (z. B. 1-b:1.x.y)"* and
    // *"- (Rück-) Lieferung des Kunden an das Netz (z. B. 1-b:2.x.y)"*.
    // `x` and `y` are free, so the Messart never enters the direction.
    for messart in [6u8, 8, 9, 29] {
        let bezug: ObisCode = format!("1-0:1.{messart}.0").parse().unwrap();
        let lieferung: ObisCode = format!("1-0:2.{messart}.0").parse().unwrap();
        assert!(bezug.is_import() && !bezug.is_export(), "{bezug}");
        assert!(
            lieferung.is_export() && !lieferung.is_import(),
            "{lieferung}"
        );
    }

    // § 2.1 and the Messart column of § 2.2: 6 Maximum, 8 Zeitintegral 1
    // (Zählerstände), 9 Zeitintegral 2 (Vorschübe), 29 Zeitintegral 5
    // (*"Lastgang (Energiemengen für Zeitintervalle von äquidistanter
    // Dauer)"*).
    assert!(ObisCode::STROM_BEZUG_MAXIMUM.is_maximum());
    assert!(ObisCode::STROM_BEZUG_TOTAL.is_zaehlerstand());
    assert!(ObisCode::STROM_BEZUG_VORSCHUB.is_vorschub());
    assert!(ObisCode::STROM_BEZUG_LASTGANG.is_lastgang());

    // § 2.2, Messgröße C: 3/4 Blindleistung positiv/negativ, 5…8 Blindleistung
    // Q I…Q IV.
    for c in 3..=8u8 {
        let code: ObisCode = format!("1-0:{c}.8.0").parse().unwrap();
        assert!(code.is_reactive(), "1-0:{c}.8.0");
    }

    // § 2.2, Tarif E: 0 Total, 1…62 Tarif, 63 Fehlerregister — a real code
    // that must parse and must not be mistaken for tariff 63.
    let fehler: ObisCode = "1-0:1.8.63".parse().unwrap();
    assert!(fehler.is_fehlerregister());
    assert_eq!(fehler.tariff(), None);
    assert_eq!("1-0:1.8.62".parse::<ObisCode>().unwrap().tariff(), Some(62));

    // § 2.3: *"Wertegruppe F wird für die Kommunikation im deutschen Gasmarkt
    // nicht verwendet."* So the canonical string carries five groups.
    assert_eq!(ObisCode::GAS_VOLUME_M3.to_string(), "7-0:3.0.0");
    assert_eq!(ObisCode::STROM_BEZUG_LASTGANG.to_string(), "1-0:1.29.0");
}

/// EDI@Energy *Codeliste der OBIS-Kennzahlen und Medien* 2.5c, § 4.3 (pp. 32–33):
/// Einzelwert Zählerstand, Profilwert Zählerstand and Z.-St.-Differenz/h of
/// every row, Ausspeisung then Einspeisung.
#[test]
fn the_gas_registers_have_the_lastgang_of_their_row() {
    let code = |s: &str| s.parse::<ObisCode>().unwrap();
    for (register, profile, hourly) in [
        ("7-0:1.0.0", "7-0:99.21.0", "7-0:99.21.15"),
        ("7-0:2.0.0", "7-0:99.22.0", "7-0:99.22.15"),
        ("7-0:3.0.0", "7-0:99.23.0", "7-0:99.23.15"),
        ("7-0:11.2.0", "7-0:99.21.2", "7-0:99.21.17"),
        ("7-0:12.2.0", "7-0:99.22.2", "7-0:99.22.17"),
        ("7-0:13.2.0", "7-0:99.23.2", "7-0:99.23.17"),
        ("7-0:31.2.0", "7-0:99.31.2", "7-0:99.31.17"),
        ("7-0:32.2.0", "7-0:99.32.2", "7-0:99.32.17"),
        ("7-0:33.2.0", "7-0:99.33.2", "7-0:99.33.17"),
        ("7-0:61.0.0", "7-0:99.61.0", "7-0:99.61.15"),
        ("7-0:62.0.0", "7-0:99.62.0", "7-0:99.62.15"),
        ("7-0:63.0.0", "7-0:99.63.0", "7-0:99.63.15"),
        ("7-0:4.0.0", "7-0:99.24.0", "7-0:99.24.15"),
        ("7-0:5.0.0", "7-0:99.25.0", "7-0:99.25.15"),
        ("7-0:6.0.0", "7-0:99.26.0", "7-0:99.26.15"),
        ("7-0:14.2.0", "7-0:99.24.2", "7-0:99.24.17"),
        ("7-0:15.2.0", "7-0:99.25.2", "7-0:99.25.17"),
        ("7-0:16.2.0", "7-0:99.26.2", "7-0:99.26.17"),
        ("7-0:34.2.0", "7-0:99.34.2", "7-0:99.34.17"),
        ("7-0:35.2.0", "7-0:99.35.2", "7-0:99.35.17"),
        ("7-0:36.2.0", "7-0:99.36.2", "7-0:99.36.17"),
        ("7-0:64.0.0", "7-0:99.64.0", "7-0:99.64.15"),
        ("7-0:65.0.0", "7-0:99.65.0", "7-0:99.65.15"),
        ("7-0:66.0.0", "7-0:99.66.0", "7-0:99.66.15"),
    ] {
        for from in [register, profile, hourly].map(code) {
            assert_eq!(from.as_lastgang(), Some(code(hourly)), "{from}");
            assert_eq!(from.as_zaehlerstand(), Some(code(register)), "{from}");
        }
    }

    // The profile rows that are no register: temperature, pressure, K-Zahl, and
    // a Normvolumen at the time base of a Betriebsvolumen's neighbour.
    for none in [
        "7-0:99.41.16",
        "7-0:99.42.16",
        "7-0:53.0.16",
        "7-0:99.33.15",
    ] {
        assert_eq!(code(none).as_lastgang(), None, "{none}");
        assert_eq!(code(none).as_zaehlerstand(), None, "{none}");
    }
}

/// The same Codeliste, § 4.1 (p. 30): Zählerstand and Zählerstandsdifferenz.
#[test]
fn the_gas_registers_have_the_zaehlerstandsdifferenz_of_their_row() {
    let code = |s: &str| s.parse::<ObisCode>().unwrap();
    for (register, difference) in [
        ("7-0:3.0.0", "7-0:3.21.0"),
        ("7-0:6.0.0", "7-0:6.21.0"),
        ("7-0:3.1.0", "7-0:3.22.0"),
        ("7-0:6.1.0", "7-0:6.22.0"),
        ("7-0:3.2.0", "7-0:3.23.0"),
        ("7-0:6.2.0", "7-0:6.23.0"),
        ("7-0:13.2.0", "7-0:13.21.0"),
        ("7-0:16.2.0", "7-0:16.21.0"),
    ] {
        for from in [register, difference].map(code) {
            assert_eq!(from.as_vorschub(), Some(code(difference)), "{from}");
            assert_eq!(from.as_zaehlerstand(), Some(code(register)), "{from}");
        }
    }
    // Only the gesamt volumes have one, and a Vorlauf or Brennwert is no register.
    for none in ["7-0:1.0.0", "7-0:12.2.0", "7-0:33.86.0", "7-0:54.0.22"] {
        assert_eq!(code(none).as_vorschub(), None, "{none}");
    }
    // Temperaturkompensiert and gemessen have no profile row in § 4.3.
    for none in ["7-0:3.1.0", "7-0:3.2.0"] {
        assert_eq!(code(none).as_lastgang(), None, "{none}");
    }
}

/// VDN *MeteringCode* 2006, A7.1.2.1: a day holds 96 registration periods,
/// the spring change day 92 and the autumn change day 100. Each, complete,
/// validates clean — and a flat 96 on the autumn day is four missing.
#[test]
fn a_day_holds_92_96_or_100_quarter_hours() {
    let now = ts("2027-01-01T00:00Z");
    for (date, count) in [
        (date(2026, 3, 29), 92),
        (date(2024, 2, 29), 96),
        (date(2026, 10, 25), 100),
    ] {
        let day = DayBoundary::Strom.day(date).unwrap();
        let slots = |n: i64| {
            let ivs = (0..n)
                .map(|i| {
                    let v = Decimal::new(1000 + (i * 37) % 200, 3);
                    MeterInterval::quarter_hour(
                        day.start() + SignedDuration::from_mins(15 * i),
                        v,
                        QualityFlag::Measured,
                    )
                    .unwrap()
                })
                .collect();
            Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, ivs).unwrap()
        };
        let report = validate(&slots(count), &Rules::strom(day, now, None));
        assert_eq!(report.grade(), Grade::A, "{date}: {:?}", report.findings);
        if count == 100 {
            let short = validate(&slots(96), &Rules::strom(day, now, None));
            let gap = short.by_rule(Rule::Gap).next().unwrap();
            assert_eq!(gap.reference, Some(dec!(4)));
        }
    }
}

// ── VDE FNN Hinweis for the Messwertverarbeiter, Kap. 3.2.4 ───────────────────

mod zaehlerstand_chain {
    use jiff::Timestamp;
    use jiff::civil::{Date, date};
    use metering::dec;
    use metering::series::reading::MeterReading;
    use metering::vee::substitute::{
        FilledReadings, Procedure, ReadingPolicy, SubstitutionReason, substitute_readings,
    };
    use metering::{DayBoundary, MeterInterval, ObisCode, QualityFlag, Resolution, Series};
    use rust_decimal::Decimal;

    fn at(d: Date) -> Timestamp {
        DayBoundary::Strom.day(d).unwrap().start()
    }

    fn policy() -> ReadingPolicy {
        ReadingPolicy::strom(SubstitutionReason::CommunicationFailure)
    }

    fn formed(filled: &FilledReadings) -> Vec<(Timestamp, Decimal, Procedure)> {
        filled
            .substitutes
            .iter()
            .map(|s| (s.at, s.value.round_dp(3), s.procedure))
            .collect()
    }

    /// Kap. 3.2.4.3, p. 21: the mME's tariffless reading carried by the
    /// advance of the multi-tariff sum — *"x(n) = 13057,788 - (504,025 -
    /// 330,205)"*, *"x(n) = 13278,112 + (933,578 - 724,349)"*, *"x(n) =
    /// 13813,295 + (1530,325 - 1323,477)"*.
    #[test]
    fn mve020_and_mve021_the_tariff_example() {
        let months = [
            (
                date(2025, 12, 1),
                [dec!(264.674), dec!(65.531), dec!(0.000)],
                None,
            ),
            (
                date(2026, 1, 1),
                [dec!(382.163), dec!(121.800), dec!(0.062)],
                Some(dec!(13057.788)),
            ),
            (
                date(2026, 2, 1),
                [dec!(545.725), dec!(178.624), dec!(0.000)],
                Some(dec!(13278.112)),
            ),
            (
                date(2026, 3, 1),
                [dec!(676.752), dec!(256.826), dec!(0.000)],
                None,
            ),
            (
                date(2026, 4, 1),
                [dec!(798.637), dec!(361.863), dec!(0.000)],
                Some(dec!(13650.318)),
            ),
            (
                date(2026, 5, 1),
                [dec!(875.862), dec!(447.615), dec!(0.000)],
                Some(dec!(13813.295)),
            ),
            (
                date(2026, 6, 1),
                [dec!(978.653), dec!(551.672), dec!(0.000)],
                None,
            ),
        ];
        let codes: [ObisCode; 3] =
            ["1-1:1.8.1", "1-1:1.8.2", "1-1:1.8.9"].map(|c| c.parse().unwrap());
        let registers = months
            .iter()
            .flat_map(|(d, values, _)| {
                codes
                    .iter()
                    .zip(values)
                    .map(|(c, v)| MeterReading::measured(at(*d), *v).with_obis(*c))
            })
            .collect();
        let mme: Vec<MeterReading> = months
            .iter()
            .filter_map(|(d, _, v)| v.map(|v| MeterReading::measured(at(*d), v)))
            .collect();
        let needed: Vec<Timestamp> = months.iter().map(|(d, ..)| at(*d)).collect();
        let p = policy().tariff_advance(registers).unwrap();
        let filled = substitute_readings(&mme, &needed, &p).unwrap();
        assert_eq!(
            formed(&filled),
            vec![
                (
                    at(date(2025, 12, 1)),
                    dec!(12883.968),
                    Procedure::TariffAdvanceAfter
                ),
                (
                    at(date(2026, 3, 1)),
                    dec!(13487.341),
                    Procedure::TariffAdvanceBefore
                ),
                (
                    at(date(2026, 6, 1)),
                    dec!(14020.143),
                    Procedure::TariffAdvanceBefore
                ),
            ]
        );
    }

    /// July 2026 as a Lastgang summing to the printed 904,412 kWh, 296,240 of
    /// it before 12 July.
    fn july() -> Series {
        let mut out = Vec::new();
        let mut i = 0;
        let mut d = date(2026, 7, 1);
        while d < date(2026, 8, 1) {
            for slot in DayBoundary::Strom
                .day(d)
                .unwrap()
                .intervals(Resolution::QUARTER_HOUR)
            {
                let v = match i {
                    0..1055 => dec!(0.280),
                    1055 => dec!(0.840),
                    1056..2975 => dec!(0.316),
                    _ => dec!(1.768),
                };
                out.push(
                    MeterInterval::quarter_hour(slot.start(), v, QualityFlag::Measured).unwrap(),
                );
                i += 1;
            }
            d = d.tomorrow().unwrap();
        }
        assert_eq!(i, 2976);
        Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, out).unwrap()
    }

    /// Kap. 3.2.4.4, pp. 21–22: *"X = 11331,763 + 904,412"*, *"X = 12236,175 –
    /// 904,412"*, and the Lücke on 12.07.2026 at 11628,003 from 296,240.
    #[test]
    fn mve022_and_mve023_the_lastgang_examples() {
        let p = policy().load(july());
        let (first, last, gap) = (
            at(date(2026, 7, 1)),
            at(date(2026, 8, 1)),
            at(date(2026, 7, 12)),
        );

        let endwert = substitute_readings(
            &[MeterReading::measured(first, dec!(11331.763))],
            &[last],
            &p,
        )
        .unwrap();
        assert_eq!(
            formed(&endwert),
            vec![(last, dec!(12236.175), Procedure::LoadBefore)]
        );

        let anfangswert = substitute_readings(
            &[MeterReading::measured(last, dec!(12236.175))],
            &[first],
            &p,
        )
        .unwrap();
        assert_eq!(
            formed(&anfangswert),
            vec![(first, dec!(11331.763), Procedure::LoadAfter)]
        );

        let both = [
            MeterReading::measured(first, dec!(11331.763)),
            MeterReading::measured(last, dec!(12236.175)),
        ];
        let luecke = substitute_readings(&both, &[gap], &p).unwrap();
        assert_eq!(
            formed(&luecke),
            vec![(gap, dec!(11628.003), Procedure::LoadBefore)]
        );
    }

    /// Kap. 3.2.4.5, p. 23: *"x(n) = 1203,802 + (11219,422-1203,802)/4"* and
    /// its two successors — by position, though the months differ in length.
    #[test]
    fn mve024_the_interpolation_example() {
        let r = |d: Date, v| MeterReading::measured(at(d), v);
        let readings = [
            r(date(2025, 9, 1), dec!(622.073)),
            r(date(2025, 10, 1), dec!(1203.802)),
            r(date(2026, 2, 1), dec!(11219.422)),
            r(date(2026, 3, 1), dec!(13552.730)),
            r(date(2026, 4, 1), dec!(15441.683)),
        ];
        let needed = [date(2025, 11, 1), date(2025, 12, 1), date(2026, 1, 1)].map(at);
        let filled = substitute_readings(&readings, &needed, &policy()).unwrap();
        assert_eq!(
            formed(&filled),
            vec![
                (needed[0], dec!(3707.707), Procedure::ReadingInterpolation),
                (needed[1], dec!(6211.612), Procedure::ReadingInterpolation),
                (needed[2], dec!(8715.517), Procedure::ReadingInterpolation),
            ]
        );
    }

    /// The MSB readings of Kap. 3.2.4.6, p. 25, 01.10.2025 to 01.03.2026.
    fn forecast_table() -> Vec<MeterReading> {
        [
            (date(2025, 10, 1), dec!(2203.802)),
            (date(2025, 11, 1), dec!(4296.733)),
            (date(2025, 12, 1), dec!(6674.684)),
            (date(2026, 1, 1), dec!(8226.092)),
            (date(2026, 2, 1), dec!(12219.422)),
            (date(2026, 3, 1), dec!(14552.730)),
        ]
        .into_iter()
        .map(|(d, v)| MeterReading::measured(at(d), v))
        .collect()
    }

    /// Kap. 3.2.4.6, p. 25, *"Jahresenergieprognose 2025 = 19000 kWh"*: *"x(n) =
    /// 2203,802 - (30*52,054)"* = 642,158 and *"x(n) = 14552,730 + (31*52,054)"*
    /// = 16166,429, on the whole table. Both need 19000/365 unrounded (the
    /// printed 52,054 is cut for display), and the 31 days of March count
    /// across the clock change.
    ///
    /// The table's readings lie 151 days apart, so the text puts Prio 6.1
    /// first: *"Liegen dem MV Zählerstände mit einem Abstand von mindestens 90
    /// Tagen … vor, und ist der Zustand des Messgerätes im Ermittlungszeitraum
    /// nicht „gesperrt“"*. The example reaches Prio 6.2 only when that
    /// condition fails. A Sperre in the window is the one state the text names
    /// that removes Prio 6.1, and with it the chain prints the example's
    /// figures. Without it the chain follows the text, not the picture.
    #[test]
    fn mve027_and_mve028_the_forecast_example() {
        let (sep, apr) = (at(date(2025, 9, 1)), at(date(2026, 4, 1)));
        let forecast = policy().forecast(date(2025, 1, 1), dec!(19000)).unwrap();

        let sperre = MeterReading::measured(at(date(2025, 11, 15)), dec!(5000));
        let blocked = forecast
            .clone()
            .blocked(sperre, at(date(2025, 11, 20)))
            .unwrap();
        let filled = substitute_readings(&forecast_table(), &[sep, apr], &blocked).unwrap();
        assert_eq!(
            formed(&filled),
            vec![
                (sep, dec!(642.158), Procedure::ReadingForecastAfter),
                (apr, dec!(16166.429), Procedure::ReadingForecastBefore),
            ]
        );

        let filled = substitute_readings(&forecast_table(), &[sep, apr], &forecast).unwrap();
        assert_eq!(
            formed(&filled),
            vec![
                (sep, dec!(0), Procedure::ReadingDailyAverageAfter),
                (apr, dec!(17087.940), Procedure::ReadingDailyAverageBefore),
            ]
        );
    }
}

/// BDEW Anwendungshilfe *Empfehlungen zum Anschluss und Betrieb von steuerbaren
/// Verbrauchseinrichtungen* (08.08.2025), Kap. 2 and 4.5.
mod bdew_steuerbare_verbrauchseinrichtungen {
    use metering::dec;
    use metering::grid::para14a::{
        Anlage, Para14aConfig, SteuVeFallgruppe as F, mindestleistung_direktansteuerung,
        mindestleistung_ems, steuerbare_verbrauchseinrichtungen,
    };
    use rust_decimal::Decimal;

    fn plants(list: &[(F, Decimal)]) -> Vec<Anlage> {
        list.iter().map(|(f, kw)| Anlage::new(*f, *kw)).collect()
    }

    /// Pages 7 and 8: which devices fall under the rules at all.
    #[test]
    fn the_group_sum_decides_who_is_steuerbar() {
        let sums = |list: &[(F, Decimal)]| -> Vec<Decimal> {
            steuerbare_verbrauchseinrichtungen(&plants(list))
                .unwrap()
                .iter()
                .map(|s| s.netzanschlussleistung_kw())
                .collect()
        };
        let (wp, klima) = (F::Waermepumpe, F::Raumkuehlung);
        assert_eq!(sums(&[(wp, dec!(2.0)), (wp, dec!(3.6))]), [dec!(5.6)]);
        assert!(sums(&[(wp, dec!(2.0)), (wp, dec!(1.6)), (klima, dec!(3.7))]).is_empty());
        assert_eq!(
            sums(&[
                (wp, dec!(2.0)),
                (wp, dec!(3.6)),
                (klima, dec!(3.7)),
                (klima, dec!(2.5)),
            ]),
            [dec!(5.6), dec!(6.2)]
        );
    }

    /// Page 35: Beispiele 1 and 2, Direktansteuerung.
    #[test]
    fn direct_control() {
        let floors = |list: &[(F, Decimal)]| -> Vec<Decimal> {
            steuerbare_verbrauchseinrichtungen(&plants(list))
                .unwrap()
                .iter()
                .map(|s| {
                    mindestleistung_direktansteuerung(s, &Para14aConfig::bk6_22_300())
                        .unwrap()
                        .kw()
                })
                .collect()
        };
        let (wp, klima) = (F::Waermepumpe, F::Raumkuehlung);
        assert_eq!(
            floors(&[
                (wp, dec!(8)),
                (wp, dec!(6)),
                (klima, dec!(5)),
                (klima, dec!(5)),
            ]),
            [dec!(5.6), dec!(4.2)]
        );
        // The Zusatzheizung counts: (2 + 6) kW + 3,6 kW.
        assert_eq!(floors(&[(wp, dec!(8)), (wp, dec!(3.6))]), [dec!(4.64)]);
    }

    /// Page 36: Beispiel 3, one EMS.
    #[test]
    fn control_through_an_ems() {
        let floor = mindestleistung_ems(
            &plants(&[
                (F::Waermepumpe, dec!(8)),
                (F::Waermepumpe, dec!(6)),
                (F::Raumkuehlung, dec!(6)),
                (F::Raumkuehlung, dec!(7)),
                (F::Ladepunkt, dec!(11)),
                (F::Ladepunkt, dec!(11)),
            ]),
            &Para14aConfig::bk6_22_300(),
        );
        assert_eq!(floor.unwrap().kw(), dec!(14.42));
    }

    /// An operator key is a label: which numbers are used changes nothing.
    #[test]
    fn relabelling_the_operators_changes_nothing() {
        let floor = |a: u32, b: u32| {
            mindestleistung_ems(
                &[
                    Anlage::new(F::Waermepumpe, dec!(20)).with_betreiber(a),
                    Anlage::new(F::Waermepumpe, dec!(15)).with_betreiber(b),
                    Anlage::new(F::Ladepunkt, dec!(11)).with_betreiber(a),
                ],
                &Para14aConfig::bk6_22_300(),
            )
        };
        assert_eq!(floor(1, 2), floor(2, 1));
        assert_eq!(floor(1, 2), floor(0, u32::MAX));
        assert_ne!(floor(1, 2), floor(1, 1));
    }
}
