//! 课表数据导出：JSON 与 iCalendar（.ics）。
//!
//! ICS 每个学期事件一条 `VEVENT`，标题为课程名，地点与描述带教师/节次，
//! 时间取自 `settings.periods`，缺失时按节次序号估算。

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::Value;
use tauri::AppHandle;

use crate::storage;

struct PeriodSpan {
    start: String,
    end: String,
}

struct Event {
    date: String,
    start: String,
    end: String,
    title: String,
    location: String,
    description: String,
    uid: String,
}

fn text_of(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

fn period_ranges(periods: &[crate::models::PeriodTime]) -> BTreeMap<u32, PeriodSpan> {
    periods
        .iter()
        .map(|slot| {
            (
                slot.index,
                PeriodSpan {
                    start: slot.start.clone(),
                    end: slot.end.clone(),
                },
            )
        })
        .collect()
}

fn fallback_period(index: u32) -> PeriodSpan {
    // 08:00 start, 45 min lessons, 10 min breaks.
    let start_minutes = 8 * 60 + (index.saturating_sub(1)) * 55;
    let end_minutes = start_minutes + 45;
    PeriodSpan {
        start: format!("{:02}:{:02}", start_minutes / 60, start_minutes % 60),
        end: format!("{:02}:{:02}", end_minutes / 60, end_minutes % 60),
    }
}

fn period_bounds(session: &Value) -> (u32, u32) {
    let periods = session.get("periods");
    let from_object = periods.and_then(|value| {
        let start = value.get("start").and_then(Value::as_u64)?;
        let end = value.get("end").and_then(Value::as_u64)?;
        Some((start as u32, end as u32))
    });
    if let Some(bounds) = from_object {
        return bounds;
    }

    let digits: Vec<u32> = text_of(periods)
        .chars()
        .filter(|ch| ch.is_ascii_digit())
        .map(|ch| ch.to_digit(10).unwrap_or(0))
        .collect();
    let (start_index, end_index) = match digits.len() {
        0 => (1, 1),
        1 => (digits[0], digits[0]),
        _ => (digits[0], digits[1]),
    };
    (start_index.max(1), end_index.max(start_index).max(1))
}

fn collect_events(schedule: &Value, periods: &[crate::models::PeriodTime]) -> Vec<Event> {
    let ranges = period_ranges(periods);
    let mut events = Vec::new();
    let mut counter = 0usize;

    let Some(weeks) = schedule.get("weeks").and_then(Value::as_array) else {
        return events;
    };
    for week in weeks {
        let week_number = week.get("week").and_then(Value::as_u64).unwrap_or(0);
        let Some(days) = week.get("days").and_then(Value::as_array) else {
            continue;
        };
        for day in days {
            let date = text_of(day.get("date"));
            if date.is_empty() {
                continue;
            }
            let Some(sessions) = day.get("sessions").and_then(Value::as_array) else {
                continue;
            };
            for session in sessions {
                let title = {
                    let course = text_of(session.get("course"));
                    if course.is_empty() {
                        text_of(session.get("courseShort"))
                    } else {
                        course
                    }
                };
                if title.is_empty() {
                    continue;
                }
                let (start_index, end_index) = period_bounds(session);
                let start_span = ranges
                    .get(&start_index)
                    .map(|slot| slot.start.clone())
                    .unwrap_or_else(|| fallback_period(start_index).start);
                let end_span = ranges
                    .get(&end_index)
                    .map(|slot| slot.end.clone())
                    .unwrap_or_else(|| fallback_period(end_index).end);

                let teacher = text_of(session.get("teacher"));
                let period_label = {
                    let label = text_of(session.get("periodLabel"));
                    if label.is_empty() {
                        if start_index == end_index {
                            format!("第{start_index}节")
                        } else {
                            format!("第{start_index}-{end_index}节")
                        }
                    } else {
                        label
                    }
                };

                counter += 1;
                events.push(Event {
                    date: date.clone(),
                    start: start_span,
                    end: end_span,
                    title,
                    location: text_of(session.get("location")),
                    description: if teacher.is_empty() {
                        period_label
                    } else {
                        format!("{period_label} · {teacher}")
                    },
                    uid: format!("week{week_number}-{date}-{counter}@class-schedule-widget"),
                });
            }
        }
    }
    events
}

fn ics_escape(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace("\r\n", "\\n")
        .replace('\n', "\\n")
}

fn ics_local(date: &str, time: &str) -> String {
    let date = date.replace('-', "");
    let time = time.replace(':', "");
    let time = format!("{time}00");
    format!("{date}T{}", &time[..6])
}

fn build_ics(schedule: &Value, periods: &[crate::models::PeriodTime]) -> String {
    let semester = text_of(schedule.get("meta").and_then(|meta| meta.get("semester")));
    let school = text_of(schedule.get("meta").and_then(|meta| meta.get("school")));
    let calendar_name = if semester.is_empty() {
        "课表".to_string()
    } else if school.is_empty() {
        semester.clone()
    } else {
        format!("{school} · {semester}")
    };

    let events = collect_events(schedule, periods);
    let mut stamp = String::new();
    for event in &events {
        let line = ics_local(&event.date, &event.start);
        if line > stamp {
            stamp = line;
        }
    }
    if stamp.is_empty() {
        stamp = "19700101T000000".into();
    }

    let mut lines: Vec<String> = vec![
        "BEGIN:VCALENDAR".into(),
        "VERSION:2.0".into(),
        "PRODID:-//ClassScheduleWidget//Schedule Export//CN".into(),
        "CALSCALE:GREGORIAN".into(),
        "METHOD:PUBLISH".into(),
        format!("X-WR-CALNAME:{}", ics_escape(&calendar_name)),
    ];

    for event in &events {
        lines.push("BEGIN:VEVENT".into());
        lines.push(format!("UID:{}", event.uid));
        lines.push(format!("DTSTAMP:{stamp}"));
        lines.push(format!(
            "DTSTART:{}",
            ics_local(&event.date, &event.start)
        ));
        lines.push(format!("DTEND:{}", ics_local(&event.date, &event.end)));
        lines.push(format!("SUMMARY:{}", ics_escape(&event.title)));
        if !event.location.is_empty() {
            lines.push(format!("LOCATION:{}", ics_escape(&event.location)));
        }
        if !event.description.is_empty() {
            lines.push(format!("DESCRIPTION:{}", ics_escape(&event.description)));
        }
        lines.push("TRANSP:OPAQUE".into());
        lines.push("END:VEVENT".into());
    }

    lines.push("END:VCALENDAR".into());
    let body = lines.join("\r\n");
    format!("{body}\r\n")
}

fn write_text(path: &str, text: &str, label: &str) -> Result<(), String> {
    storage::write_atomic(&PathBuf::from(path), text.as_bytes())
        .map_err(|e| format!("{label}失败: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample_schedule() -> Value {
        json!({
            "meta": { "semester": "2025 秋季" },
            "weeks": [{
                "week": 1,
                "startDate": "2025-09-01",
                "days": [{
                    "weekday": "周一",
                    "date": "2025-09-01",
                    "sessions": [{
                        "periods": { "start": 1, "end": 2 },
                        "course": "高等数学, 一",
                        "location": "A101; 东楼",
                        "teacher": "张老师"
                    }]
                }]
            }]
        })
    }

    #[test]
    fn period_bounds_read_nested_object_and_legacy_label() {
        assert_eq!(period_bounds(&json!({ "periods": { "start": 3, "end": 4 } })), (3, 4));
        assert_eq!(period_bounds(&json!({ "periods": "第3-4节" })), (3, 4));
        assert_eq!(period_bounds(&json!({ "periods": "5" })), (5, 5));
        assert_eq!(period_bounds(&json!({})), (1, 1));
    }

    #[test]
    fn ics_contains_escaped_summary_and_times() {
        let periods = vec![
            crate::models::PeriodTime { index: 1, start: "08:00".into(), end: "08:45".into() },
            crate::models::PeriodTime { index: 2, start: "08:55".into(), end: "09:40".into() },
        ];
        let text = build_ics(&sample_schedule(), &periods);
        assert!(text.starts_with("BEGIN:VCALENDAR\r\n"));
        assert!(text.contains("DTSTART:20250901T080000"));
        assert!(text.contains("DTEND:20250901T094000"));
        assert!(text.contains("SUMMARY:高等数学\\, 一"));
        assert!(text.contains("LOCATION:A101\\; 东楼"));
        assert!(text.ends_with("END:VCALENDAR\r\n"));
    }

    #[test]
    fn ics_falls_back_to_default_times_when_periods_missing() {
        let mut schedule = sample_schedule();
        schedule["weeks"][0]["days"][0]["sessions"][0]["periods"] = json!({ "start": 3, "end": 4 });
        let text = build_ics(&schedule, &[]);
        assert!(text.contains("DTSTART:20250901T095000"), "{text}");
        assert!(text.contains("DTEND:20250901T113000"), "{text}");
    }
}

#[tauri::command]
pub fn export_schedule_file(
    app: AppHandle,
    path: String,
    format: String,
    periods: Vec<crate::models::PeriodTime>,
) -> Result<(), String> {
    let schedule = storage::load_schedule(&app).ok_or_else(|| "尚未导入课表".to_string())?;
    match format.as_str() {
        "ics" => write_text(&path, &build_ics(&schedule, &periods), "导出 ICS"),
        "json" => {
            let text = serde_json::to_string_pretty(&schedule).map_err(|e| e.to_string())?;
            write_text(&path, &format!("{text}\n"), "导出 JSON")
        }
        other => Err(format!("不支持的导出格式: {other}")),
    }
}
