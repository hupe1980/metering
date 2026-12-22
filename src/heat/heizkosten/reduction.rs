//! The 3 % reduction rights of HeizkostenV § 12 Abs. 1 Sätze 2 and 3.

use jiff::ToSpan;
use jiff::civil::{Date, date};
use rust_decimal::Decimal;

use crate::dec;

/// The last install day under § 5 Abs. 3: *"bis zum 1. Dezember 2021"*. A
/// device installed later falls under § 5 Abs. 2 Satz 1.
const LAST_EXISTING_INSTALL: Date = date(2021, 12, 1);
/// The first day after the § 5 Abs. 3 Satz 1 deadline, 31 December 2026.
const RETROFIT_DEADLINE_PASSED: Date = date(2027, 1, 1);
/// § 6a Abs. 1 Nr. 2: monthly *"ab dem 1. Januar 2022"*.
const MONTHLY_FROM: Date = date(2022, 1, 1);

/// One device for recording heat or warm-water consumption (§ 5 Abs. 1 Satz 1,
/// § 9 Abs. 2 Satz 1) that the user's bill depends on.
///
/// ```
/// use jiff::civil::date;
/// use metering::heat::heizkosten::Device;
///
/// // Installed in 2019, retrofitted for remote reading in March 2027.
/// let device = Device::new(date(2019, 5, 1)).retrofitted(date(2027, 3, 1));
/// assert_eq!(device.remote_from, Some(date(2027, 3, 1)));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Device {
    /// The day it was installed.
    pub installed: Date,
    /// The first day it was remotely readable (§ 5 Abs. 2 Satz 2: readable
    /// without access to the unit); `None` if never.
    pub remote_from: Option<Date>,
    /// The first day it was no longer in service; `None` while it is.
    pub removed: Option<Date>,
    /// Installed after 1 December 2021 to replace or complete one meter of an
    /// overall system whose other meters are not remotely readable (§ 5 Abs. 2
    /// Satz 4). The § 5 Abs. 3 deadline then applies.
    pub completes_non_remote_system: bool,
    /// Retrofitting is technically impossible or an undue hardship (§ 5 Abs. 3
    /// Satz 2). Only for a device § 5 Abs. 3 covers.
    pub retrofit_exempt: bool,
}

impl Device {
    /// A device installed on `installed`, not remotely readable, still in service.
    #[must_use]
    pub const fn new(installed: Date) -> Self {
        Self {
            installed,
            remote_from: None,
            removed: None,
            completes_non_remote_system: false,
            retrofit_exempt: false,
        }
    }

    /// Remotely readable from installation.
    #[must_use]
    pub const fn remote(mut self) -> Self {
        self.remote_from = Some(self.installed);
        self
    }

    /// Remotely readable from `day`, by retrofitting.
    #[must_use]
    pub const fn retrofitted(mut self, day: Date) -> Self {
        self.remote_from = Some(day);
        self
    }

    /// No longer in service from `day`.
    #[must_use]
    pub const fn removed(mut self, day: Date) -> Self {
        self.removed = Some(day);
        self
    }

    /// See [`completes_non_remote_system`](Self::completes_non_remote_system).
    #[must_use]
    pub const fn completing_non_remote_system(mut self) -> Self {
        self.completes_non_remote_system = true;
        self
    }

    /// See [`retrofit_exempt`](Self::retrofit_exempt).
    #[must_use]
    pub const fn exempt_from_retrofit(mut self) -> Self {
        self.retrofit_exempt = true;
        self
    }

    /// The first day it is remotely readable and the first day it is not in
    /// service, as one half-open span.
    fn remote_span(&self) -> Option<(Date, Option<Date>)> {
        self.remote_from
            .map(|from| (from.max(self.installed), self.removed))
    }
}

/// The § 5 sentence that sets a device's duty to be remotely readable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum RemoteReadingRule {
    /// Installed after 1 December 2021: remotely readable from installation.
    Installation,
    /// Installed by 1 December 2021: remotely readable by 31 December 2026.
    Retrofit,
    /// Installed after 1 December 2021 into a non-remote overall system: the
    /// retrofit deadline of § 5 Abs. 3 applies.
    SystemCompletion,
    /// Retrofitting is impossible or an undue hardship: no duty.
    Exemption,
}

impl RemoteReadingRule {
    /// A short German name, for display.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Installation => "Einbau nach dem 1. Dezember 2021",
            Self::Retrofit => "Nachrüstung bis zum 31. Dezember 2026",
            Self::SystemCompletion => "Ersatz oder Ergänzung in einem Gesamtsystem",
            Self::Exemption => "technisch nicht möglich oder unbillige Härte",
        }
    }

    /// The sentence, as a citation.
    #[must_use]
    pub const fn citation(self) -> &'static str {
        match self {
            Self::Installation => "HeizkostenV § 5 Abs. 2 Satz 1",
            Self::Retrofit => "HeizkostenV § 5 Abs. 3 Satz 1",
            Self::SystemCompletion => "HeizkostenV § 5 Abs. 2 Satz 4, Abs. 3 Satz 1",
            Self::Exemption => "HeizkostenV § 5 Abs. 3 Satz 2",
        }
    }
}

/// One of the two 3 % rights of § 12 Abs. 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Right {
    /// No remotely readable device, contrary to § 5 Abs. 2 or 3 (Satz 2).
    RemoteReading,
    /// § 6a information not, or not completely, communicated (Satz 3).
    Information,
}

impl Right {
    /// Both rights, in the order of their sentences.
    pub const ALL: [Self; 2] = [Self::RemoteReading, Self::Information];

    /// The percentage by which the user may reduce their share: *"um 3 vom Hundert"*.
    #[must_use]
    pub const fn percent(self) -> Decimal {
        dec!(3)
    }

    /// A short German name, for display.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::RemoteReading => "keine fernablesbare Ausstattung",
            Self::Information => "Informationen nach § 6a nicht vollständig mitgeteilt",
        }
    }

    /// The sentence, as a citation.
    #[must_use]
    pub const fn citation(self) -> &'static str {
        match self {
            Self::RemoteReading => "HeizkostenV § 12 Abs. 1 Satz 2",
            Self::Information => "HeizkostenV § 12 Abs. 1 Satz 3",
        }
    }
}

/// What one device means for one billing period.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct DeviceFinding {
    /// The sentence that sets the device's duty.
    pub rule: RemoteReadingRule,
    /// The first and last day of the period on which the device was in service,
    /// owed remote reading, and was not remotely readable.
    pub breach: Option<(Date, Date)>,
}

impl DeviceFinding {
    /// [`Right::RemoteReading`] when the device was in breach on any day of the period.
    #[must_use]
    pub const fn right(&self) -> Option<Right> {
        match self.breach {
            Some(_) => Some(Right::RemoteReading),
            None => None,
        }
    }
}

/// The monthly information of § 6a Abs. 1 Nr. 2 over one billing period.
/// Months are `(year, month)`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct InformationFinding {
    /// Months wholly inside the period, from January 2022, on every day of which
    /// a remotely readable device was in service.
    pub owed: Vec<(i16, i8)>,
    /// Owed months not marked as delivered.
    pub missing: Vec<(i16, i8)>,
    /// Months wholly inside the period, from January 2022, in which a remotely
    /// readable device served on some days but not all. The statute does not say
    /// whether information is owed for them; they are not judged.
    pub partly_served: Vec<(i16, i8)>,
}

impl InformationFinding {
    /// [`Right::Information`] when an owed month is missing.
    #[must_use]
    pub fn right(&self) -> Option<Right> {
        (!self.missing.is_empty()).then_some(Right::Information)
    }
}

/// The findings for one user and billing period — [`reduction_rights`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ReductionRights {
    /// One finding per device, in input order.
    pub devices: Vec<DeviceFinding>,
    /// The § 6a monthly information.
    pub information: InformationFinding,
}

impl ReductionRights {
    /// Whether `right` applies to this period.
    #[must_use]
    pub fn applies(&self, right: Right) -> bool {
        match right {
            Right::RemoteReading => self.devices.iter().any(|d| d.breach.is_some()),
            Right::Information => !self.information.missing.is_empty(),
        }
    }

    /// The rights that apply, in the order of their sentences.
    pub fn rights(&self) -> impl Iterator<Item = Right> + '_ {
        Right::ALL.into_iter().filter(|&r| self.applies(r))
    }
}

/// Why the reduction rights could not be assessed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ReductionError {
    /// The period's last day is before its first.
    #[error("the billing period ends on {last} before it starts on {first}")]
    PeriodReversed {
        /// First day.
        first: Date,
        /// Last day.
        last: Date,
    },
    /// Remotely readable before it was installed.
    #[error("device {0} is remotely readable before it was installed")]
    RemoteBeforeInstalled(usize),
    /// Removed on or before the day it was installed.
    #[error("device {0} is removed before it was in service")]
    RemovedBeforeInstalled(usize),
    /// The § 5 Abs. 3 Satz 2 exception claimed for a device § 5 Abs. 2 Satz 1 covers.
    #[error("device {0} claims the § 5 Abs. 3 Satz 2 exception but falls under § 5 Abs. 2 Satz 1")]
    ExemptionOutsideRetrofit(usize),
    /// A delivered month is not a calendar month.
    #[error("{year}-{month} is not a calendar month")]
    Month {
        /// Year.
        year: i16,
        /// Month.
        month: i8,
    },
    /// A day after the period leaves the supported calendar.
    #[error("the period leaves the supported calendar")]
    Calendar,
}

/// Assess the two 3 % rights of HeizkostenV § 12 Abs. 1 for one user and one
/// billing period `first..=last`.
///
/// `devices` are the devices the user's bill depends on. `delivered` lists the
/// months `(year, month)` for which the § 6a Abs. 2 information was communicated
/// completely.
///
/// - **Satz 2.** A device installed after 1 December 2021 must be remotely
///   readable from installation (§ 5 Abs. 2 Satz 1). One installed by that day,
///   or under § 5 Abs. 2 Satz 4, must be from 1 January 2027 (§ 5 Abs. 3
///   Satz 1), unless § 5 Abs. 3 Satz 2 exempts it.
/// - **Satz 3.** § 6a Abs. 1 Nr. 2 owes monthly information from January 2022
///   while a remotely readable device is installed. Without one, nothing is
///   owed and the right cannot arise.
///
/// What the statute leaves open stays with the caller: whether the two rights
/// add up, whether a breach on some days reduces the whole bill, the § 6a duties
/// besides the monthly information, and owners in a Wohnungseigentümer­gemeinschaft
/// (§ 12 Abs. 1 Satz 4). A device that is remotely readable but cannot be
/// connected to a Smart-Meter-Gateway (§ 5 Abs. 2 Satz 3, Abs. 4) is no Satz 2
/// ground.
///
/// § 6a Abs. 1 Nr. 1 (for periods beginning from 1 December 2021: quarterly on
/// request or with electronic billing, otherwise at least twice a year) is not
/// judged. From January 2022 the monthly duty of Nr. 2 covers every interval
/// it asks for, so Nr. 1 can matter only in December 2021 or in a month listed
/// in `partly_served`, and "at least twice a year" cannot be judged within one
/// month. Those months are the caller's.
///
/// ```
/// use jiff::civil::date;
/// use metering::heat::heizkosten::{reduction_rights, Device, RemoteReadingRule, Right};
///
/// let old = Device::new(date(2021, 12, 1));
/// let year_2026 = reduction_rights(&[old], date(2026, 1, 1), date(2026, 12, 31), &[])?;
/// assert_eq!(year_2026.devices[0].rule, RemoteReadingRule::Retrofit);
/// assert!(!year_2026.applies(Right::RemoteReading));
///
/// let year_2027 = reduction_rights(&[old], date(2027, 1, 1), date(2027, 12, 31), &[])?;
/// assert_eq!(year_2027.devices[0].breach, Some((date(2027, 1, 1), date(2027, 12, 31))));
/// assert_eq!(Right::RemoteReading.citation(), "HeizkostenV § 12 Abs. 1 Satz 2");
/// # Ok::<(), metering::heat::heizkosten::ReductionError>(())
/// ```
///
/// # Errors
///
/// [`ReductionError`] for a reversed period, contradictory device facts, the
/// exception on a device § 5 Abs. 2 Satz 1 covers, or a delivered month that is
/// not a calendar month.
pub fn reduction_rights(
    devices: &[Device],
    first: Date,
    last: Date,
    delivered: &[(i16, i8)],
) -> Result<ReductionRights, ReductionError> {
    if last < first {
        return Err(ReductionError::PeriodReversed { first, last });
    }
    let end = last.tomorrow().map_err(|_| ReductionError::Calendar)?;
    for &(year, month) in delivered {
        Date::new(year, month, 1).map_err(|_| ReductionError::Month { year, month })?;
    }
    let devices_found = devices
        .iter()
        .enumerate()
        .map(|(index, device)| finding(index, device, first, end))
        .collect::<Result<Vec<_>, _>>()?;

    let mut information = InformationFinding {
        owed: Vec::new(),
        missing: Vec::new(),
        partly_served: Vec::new(),
    };
    let mut month = first.max(MONTHLY_FROM).first_of_month();
    if month < first {
        month = month
            .checked_add(1.month())
            .map_err(|_| ReductionError::Calendar)?;
    }
    while month.last_of_month() <= last {
        let month_end = month
            .checked_add(1.month())
            .map_err(|_| ReductionError::Calendar)?;
        let key = (month.year(), month.month());
        match served_days(devices, month, month_end) {
            Served::All => {
                information.owed.push(key);
                if !delivered.contains(&key) {
                    information.missing.push(key);
                }
            }
            Served::Some => information.partly_served.push(key),
            Served::None => {}
        }
        month = month_end;
    }
    Ok(ReductionRights {
        devices: devices_found,
        information,
    })
}

fn finding(
    index: usize,
    device: &Device,
    first: Date,
    end: Date,
) -> Result<DeviceFinding, ReductionError> {
    if device.remote_from.is_some_and(|d| d < device.installed) {
        return Err(ReductionError::RemoteBeforeInstalled(index));
    }
    if device.removed.is_some_and(|d| d <= device.installed) {
        return Err(ReductionError::RemovedBeforeInstalled(index));
    }
    let under_retrofit =
        device.installed <= LAST_EXISTING_INSTALL || device.completes_non_remote_system;
    let (rule, owed_from) = match (under_retrofit, device.retrofit_exempt) {
        (false, true) => return Err(ReductionError::ExemptionOutsideRetrofit(index)),
        (false, false) => (RemoteReadingRule::Installation, Some(device.installed)),
        (true, true) => (RemoteReadingRule::Exemption, None),
        (true, false) if device.installed > LAST_EXISTING_INSTALL => (
            RemoteReadingRule::SystemCompletion,
            Some(RETROFIT_DEADLINE_PASSED),
        ),
        (true, false) => (RemoteReadingRule::Retrofit, Some(RETROFIT_DEADLINE_PASSED)),
    };
    // In breach on [from, until): owed, in service and not yet remotely readable.
    let breach = owed_from.and_then(|owed| {
        let from = owed.max(device.installed).max(first);
        let until = [device.removed, device.remote_from, Some(end)]
            .into_iter()
            .flatten()
            .min()
            .unwrap_or(end);
        (from < until).then(|| (from, until.yesterday().unwrap_or(until)))
    });
    Ok(DeviceFinding { rule, breach })
}

enum Served {
    All,
    Some,
    None,
}

/// Whether a remotely readable device served on every day, some days or no day of `[from, until)`.
fn served_days(devices: &[Device], from: Date, until: Date) -> Served {
    let spans: Vec<_> = devices.iter().filter_map(Device::remote_span).collect();
    let covered = |day: Date| {
        spans
            .iter()
            .any(|&(start, end)| start <= day && end.is_none_or(|e| day < e))
    };
    let days = from
        .series(1.day())
        .take_while(|&day| day < until)
        .map(covered);
    let (mut any, mut all) = (false, true);
    for served in days {
        any |= served;
        all &= served;
    }
    match (any, all) {
        (true, true) => Served::All,
        (true, false) => Served::Some,
        _ => Served::None,
    }
}
