//! Время на часах пользователя: стандартная библиотека часового пояса не знает.

/// Год, месяц, день, час, минута.
type Moment = [u16; 5];

#[cfg(windows)]
fn local(millis: u64) -> Option<Moment> {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    // FILETIME считает сотни наносекунд от 1601 года.
    let ticks = millis.checked_mul(10_000)?.checked_add(116_444_736_000_000_000)?;
    let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let zero = SYSTEMTIME { wYear: 0, wMonth: 0, wDayOfWeek: 0, wDay: 0, wHour: 0, wMinute: 0, wSecond: 0, wMilliseconds: 0 };
    let (mut world, mut here) = (zero, zero);
    // SAFETY: обе функции только читают и заполняют переданные структуры; пустой пояс означает нынешний.
    let done = unsafe {
        FileTimeToSystemTime(&file, &mut world) != 0 && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &world, &mut here) != 0
    };
    done.then_some([here.wYear, here.wMonth, here.wDay, here.wHour, here.wMinute])
}

#[cfg(not(windows))]
fn local(millis: u64) -> Option<Moment> {
    // Без часового пояса: день и месяц — по числу дней от начала марта.
    let minutes = millis / 60_000;
    let days = i64::try_from(minutes / 1440).ok()? + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let rest = day - (365 * year + year / 4 - year / 100);
    let month = (5 * rest + 2) / 153;
    let date = rest - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = year + era * 400 + i64::from(month <= 2);
    Some([year as u16, month as u16, date as u16, (minutes / 60 % 24) as u16, (minutes % 60) as u16])
}

/// Время на часах с секундами.
pub fn time() -> String {
    time_of(std::time::SystemTime::now())
}

pub fn time_of(at: std::time::SystemTime) -> String {
    let millis = at.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    local(millis).map_or(String::new(), |[.., hour, minute]| format!("{hour:02}:{minute:02}:{:02}", millis / 1000 % 60))
}

/// «14:03» — сегодня, «23.12 14:03» — раньше, с годом — в другом году.
pub fn moment(millis: u64, now: u64) -> String {
    let (Some([year, month, day, hour, minute]), Some(now)) = (local(millis), local(now)) else { return String::new() };
    let time = format!("{hour:02}:{minute:02}");
    if [year, month, day] == now[..3] {
        time
    } else if year == now[0] {
        format!("{day:02}.{month:02} {time}")
    } else {
        format!("{day:02}.{month:02}.{year} {time}")
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_moment_is_as_short_as_the_day_allows() {
        // Полдень по Гринвичу 25 декабря 2026 года.
        let noon = 1_798_200_000_000;
        let day = 86_400_000;
        assert_eq!(super::moment(noon, noon).len(), 5);
        assert_eq!(super::moment(noon - 3 * day, noon).len(), 11);
        let old = super::moment(noon - 400 * day, noon);
        assert!(old.len() == 16 && old.contains(".11.2025 "), "{old}");
        // Летнее время здесь не проверить, но минуты от пояса обычно не меняются.
        assert!(super::moment(noon + 7 * 60_000, noon).ends_with('7'));
    }
}
