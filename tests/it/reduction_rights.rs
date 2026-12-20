//! HeizkostenV § 12 Abs. 1 Sätze 2 and 3, on both sides of every day the
//! statute names.

use jiff::civil::{Date, date};
use metering::dec;
use metering::heat::heizkosten::{
    Device, ReductionError, RemoteReadingRule, Right, reduction_rights,
};

fn year(y: i16) -> (Date, Date) {
    (date(y, 1, 1), date(y, 12, 31))
}

fn months(y: i16) -> Vec<(i16, i8)> {
    (1..=12).map(|m| (y, m)).collect()
}

#[test]
fn a_device_installed_on_1_december_2021_has_until_the_end_of_2026() {
    let device = Device::new(date(2021, 12, 1));
    let (first, last) = year(2026);
    let rights = reduction_rights(&[device], first, last, &[]).unwrap();
    assert_eq!(rights.devices[0].rule, RemoteReadingRule::Retrofit);
    assert_eq!(
        rights.devices[0].rule.citation(),
        "HeizkostenV § 5 Abs. 3 Satz 1"
    );
    assert_eq!(rights.devices[0].breach, None);
    assert!(!rights.applies(Right::RemoteReading));

    // A billing year across the deadline: in breach from 1 January 2027 only.
    let across = reduction_rights(&[device], date(2026, 7, 1), date(2027, 6, 30), &[]).unwrap();
    assert_eq!(
        across.devices[0].breach,
        Some((date(2027, 1, 1), date(2027, 6, 30)))
    );
    assert_eq!(across.devices[0].right(), Some(Right::RemoteReading));
    assert_eq!(across.rights().collect::<Vec<_>>(), [Right::RemoteReading]);
}

#[test]
fn a_device_installed_on_2_december_2021_is_owed_remote_reading_from_installation() {
    let device = Device::new(date(2021, 12, 2));
    let rights = reduction_rights(&[device], date(2021, 12, 1), date(2021, 12, 31), &[]).unwrap();
    assert_eq!(rights.devices[0].rule, RemoteReadingRule::Installation);
    assert_eq!(
        rights.devices[0].rule.citation(),
        "HeizkostenV § 5 Abs. 2 Satz 1"
    );
    assert_eq!(
        rights.devices[0].breach,
        Some((date(2021, 12, 2), date(2021, 12, 31)))
    );
    assert_eq!(
        Right::RemoteReading.citation(),
        "HeizkostenV § 12 Abs. 1 Satz 2"
    );
    assert_eq!(Right::RemoteReading.percent(), dec!(3));
}

#[test]
fn retrofitting_and_removal_end_the_breach() {
    let (first, last) = year(2027);
    let retrofitted = Device::new(date(2015, 3, 1)).retrofitted(date(2027, 4, 1));
    let replaced = Device::new(date(2015, 3, 1)).removed(date(2027, 2, 15));
    let successor = Device::new(date(2027, 2, 15)).remote();
    let rights = reduction_rights(
        &[retrofitted, replaced, successor],
        first,
        last,
        &months(2027),
    )
    .unwrap();
    assert_eq!(
        rights.devices[0].breach,
        Some((date(2027, 1, 1), date(2027, 3, 31)))
    );
    assert_eq!(
        rights.devices[1].breach,
        Some((date(2027, 1, 1), date(2027, 2, 14)))
    );
    assert_eq!(rights.devices[2].breach, None);
    // Retrofitted and removed before the period: no breach in it.
    let later = reduction_rights(
        &[retrofitted, replaced],
        date(2028, 1, 1),
        date(2028, 12, 31),
        &[],
    )
    .unwrap();
    assert!(later.devices.iter().all(|d| d.breach.is_none()));
}

#[test]
fn the_two_exceptions_of_section_5() {
    let (first, last) = year(2027);
    let exempt = Device::new(date(2010, 1, 1)).exempt_from_retrofit();
    let completion = Device::new(date(2023, 6, 1)).completing_non_remote_system();
    let rights = reduction_rights(&[exempt, completion], first, last, &[]).unwrap();
    assert_eq!(rights.devices[0].rule, RemoteReadingRule::Exemption);
    assert_eq!(
        rights.devices[0].rule.citation(),
        "HeizkostenV § 5 Abs. 3 Satz 2"
    );
    assert_eq!(rights.devices[0].breach, None);
    assert_eq!(rights.devices[1].rule, RemoteReadingRule::SystemCompletion);
    assert_eq!(rights.devices[1].breach, Some((first, last)));

    // Before the deadline a completion is compliant.
    let before =
        reduction_rights(&[completion], date(2026, 1, 1), date(2026, 12, 31), &[]).unwrap();
    assert_eq!(before.devices[0].breach, None);

    // The hardship exception does not reach a device § 5 Abs. 2 Satz 1 covers.
    let new = Device::new(date(2023, 6, 1)).exempt_from_retrofit();
    assert_eq!(
        reduction_rights(&[new], first, last, &[]),
        Err(ReductionError::ExemptionOutsideRetrofit(0))
    );
}

#[test]
fn no_remote_device_means_no_monthly_information_is_owed() {
    let (first, last) = year(2027);
    let rights = reduction_rights(&[Device::new(date(2010, 1, 1))], first, last, &[]).unwrap();
    assert!(rights.information.owed.is_empty());
    assert!(rights.information.missing.is_empty());
    assert!(!rights.applies(Right::Information));
    // The Satz 2 right is there instead.
    assert!(rights.applies(Right::RemoteReading));
}

#[test]
fn each_missing_month_is_listed_and_a_partly_served_month_is_not_judged() {
    let (first, last) = year(2026);
    let device = Device::new(date(2026, 3, 10)).remote();
    let delivered = [(2026, 4), (2026, 5), (2026, 7), (2026, 8), (2026, 9)];
    let rights = reduction_rights(&[device], first, last, &delivered).unwrap();
    assert_eq!(rights.information.partly_served, [(2026, 3)]);
    assert_eq!(
        rights.information.owed,
        (4..=12).map(|m| (2026, m)).collect::<Vec<_>>()
    );
    assert_eq!(
        rights.information.missing,
        [(2026, 6), (2026, 10), (2026, 11), (2026, 12)]
    );
    assert_eq!(rights.information.right(), Some(Right::Information));
    assert_eq!(
        Right::Information.citation(),
        "HeizkostenV § 12 Abs. 1 Satz 3"
    );
    assert_eq!(rights.rights().collect::<Vec<_>>(), [Right::Information]);

    let complete = reduction_rights(&[device], first, last, &months(2026)).unwrap();
    assert!(complete.rights().next().is_none());
}

#[test]
fn monthly_information_is_owed_from_january_2022_and_only_for_whole_months_of_the_period() {
    let device = Device::new(date(2021, 12, 2)).remote();
    let rights = reduction_rights(&[device], date(2021, 12, 2), date(2022, 3, 15), &[]).unwrap();
    assert_eq!(rights.information.owed, [(2022, 1), (2022, 2)]);
    assert!(rights.information.partly_served.is_empty());
}

#[test]
fn contradictory_input_is_refused() {
    let (first, last) = year(2027);
    assert_eq!(
        reduction_rights(&[], last, first, &[]),
        Err(ReductionError::PeriodReversed {
            first: last,
            last: first
        })
    );
    let early = Device::new(date(2020, 1, 1)).retrofitted(date(2019, 1, 1));
    assert_eq!(
        reduction_rights(&[early], first, last, &[]),
        Err(ReductionError::RemoteBeforeInstalled(0))
    );
    let removed = Device::new(date(2020, 1, 1)).removed(date(2020, 1, 1));
    assert_eq!(
        reduction_rights(&[removed], first, last, &[]),
        Err(ReductionError::RemovedBeforeInstalled(0))
    );
    assert_eq!(
        reduction_rights(&[], first, last, &[(2027, 13)]),
        Err(ReductionError::Month {
            year: 2027,
            month: 13
        })
    );
}
