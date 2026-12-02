use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn system_time_ms(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn local_date_of_ms(ms: u64) -> chrono::NaiveDate {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_millis_opt(ms as i64)
        .single()
        .map(|dt| dt.date_naive())
        .unwrap_or_else(|| chrono::Local::now().date_naive())
}

pub fn local_midnight_ms(date: chrono::NaiveDate) -> u64 {
    use chrono::TimeZone;
    let midnight = date.and_hms_opt(0, 0, 0).expect("valid midnight");
    chrono::Local
        .from_local_datetime(&midnight)
        .earliest()
        .map(|dt| dt.timestamp_millis().max(0) as u64)
        .unwrap_or(0)
}
