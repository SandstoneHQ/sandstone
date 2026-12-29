use super::*;

fn file(events: &str) -> Vec<u8> {
    format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{}END:VCALENDAR\r\n", events.trim_start().lines().map(|l| format!("{}\r\n", l.trim())).collect::<String>()).into_bytes()
}

fn day(s: &str) -> i64 {
    stamp(s).unwrap().0 / DAY
}

fn zone(name: &str) -> impl Fn(i64) -> i64 {
    let z = IanaTimeZone::parse(name).unwrap();
    move |t| i64::from(z.offset_secs_at(t).unwrap())
}

/// What is on, as `20261228T0930 title`, for somebody in Berlin.
fn on(c: &Calendar, from: &str, to: &str) -> Vec<String> {
    c.between(day(from), day(to), &zone("Europe/Berlin")).into_iter().map(|t| {
        let one = |d: Date| {
            let (y, m, n) = when::date(d.day);
            format!("{y}{m:02}{n:02}{}", d.minute.map_or(String::new(), |m| format!("T{:02}{:02}", m / 60, m % 60)))
        };
        let end = if t.end == t.start { String::new() } else { format!("-{}", one(t.end)) };
        format!("{}{end} {}", one(t.start), c.events[t.event].title)
    }).collect()
}

/// The examples of the standard, with the days it says they fall on.
const STANDARD: &[(&str, &str, &str)] = &[
    ("19970902", "FREQ=DAILY;COUNT=10", "1997 9: 2 3 4 5 6 7 8 9 10 11"),
    ("19970902", "FREQ=DAILY;INTERVAL=10;COUNT=5", "1997 9: 2 12 22 10: 2 12"),
    ("19970902", "FREQ=WEEKLY;COUNT=10", "1997 9: 2 9 16 23 30 10: 7 14 21 28 11: 4"),
    ("19970902", "FREQ=WEEKLY;INTERVAL=2;WKST=SU", "1997 9: 2 16 30 10: 14 28 11: 11 25 12: 9 23 1998 1: 6 20 2: 3"),
    ("19970902", "FREQ=WEEKLY;UNTIL=19971007T000000Z;WKST=SU;BYDAY=TU,TH", "1997 9: 2 4 9 11 16 18 23 25 30 10: 2"),
    ("19970901", "FREQ=WEEKLY;INTERVAL=2;UNTIL=19971224T000000Z;WKST=SU;BYDAY=MO,WE,FR", "1997 9: 1 3 5 15 17 19 29 10: 1 3 13 15 17 27 29 31 11: 10 12 14 24 26 28 12: 8 10 12 22"),
    ("19970902", "FREQ=WEEKLY;INTERVAL=2;COUNT=8;WKST=SU;BYDAY=TU,TH", "1997 9: 2 4 16 18 30 10: 2 14 16"),
    ("19970905", "FREQ=MONTHLY;COUNT=10;BYDAY=1FR", "1997 9: 5 10: 3 11: 7 12: 5 1998 1: 2 2: 6 3: 6 4: 3 5: 1 6: 5"),
    ("19970907", "FREQ=MONTHLY;INTERVAL=2;COUNT=10;BYDAY=1SU,-1SU", "1997 9: 7 28 11: 2 30 1998 1: 4 25 3: 1 29 5: 3 31"),
    ("19970922", "FREQ=MONTHLY;COUNT=6;BYDAY=-2MO", "1997 9: 22 10: 20 11: 17 12: 22 1998 1: 19 2: 16"),
    ("19970928", "FREQ=MONTHLY;BYMONTHDAY=-3", "1997 9: 28 10: 29 11: 28 12: 29 1998 1: 29 2: 26"),
    ("19970902", "FREQ=MONTHLY;COUNT=10;BYMONTHDAY=2,15", "1997 9: 2 15 10: 2 15 11: 2 15 12: 2 15 1998 1: 2 15"),
    ("19970930", "FREQ=MONTHLY;COUNT=10;BYMONTHDAY=1,-1", "1997 9: 30 10: 1 31 11: 1 30 12: 1 31 1998 1: 1 31 2: 1"),
    ("19970910", "FREQ=MONTHLY;INTERVAL=18;COUNT=10;BYMONTHDAY=10,11,12,13,14,15", "1997 9: 10 11 12 13 14 15 1999 3: 10 11 12 13"),
    ("19970902", "FREQ=MONTHLY;INTERVAL=2;BYDAY=TU", "1997 9: 2 9 16 23 30 11: 4 11 18 25 1998 1: 6 13 20 27 3: 3"),
    ("19970610", "FREQ=YEARLY;COUNT=10;BYMONTH=6,7", "1997 6: 10 7: 10 1998 6: 10 7: 10 1999 6: 10 7: 10 2000 6: 10 7: 10 2001 6: 10 7: 10"),
    ("19970310", "FREQ=YEARLY;INTERVAL=2;COUNT=10;BYMONTH=1,2,3", "1997 3: 10 1999 1: 10 2: 10 3: 10 2001 1: 10 2: 10 3: 10 2003 1: 10 2: 10 3: 10"),
    ("19970101", "FREQ=YEARLY;INTERVAL=3;COUNT=10;BYYEARDAY=1,100,200", "1997 1: 1 4: 10 7: 19 2000 1: 1 4: 9 7: 18 2003 1: 1 4: 10 7: 19 2006 1: 1"),
    ("19970519", "FREQ=YEARLY;BYDAY=20MO", "1997 5: 19 1998 5: 18 1999 5: 17"),
    ("19970313", "FREQ=YEARLY;BYMONTH=3;BYDAY=TH", "1997 3: 13 20 27 1998 3: 5 12 19 26 1999 3: 4 11 18 25"),
    ("19980213", "FREQ=MONTHLY;BYDAY=FR;BYMONTHDAY=13", "1998 2: 13 3: 13 11: 13 1999 8: 13 2000 10: 13"),
    ("19970913", "FREQ=MONTHLY;BYDAY=SA;BYMONTHDAY=7,8,9,10,11,12,13", "1997 9: 13 10: 11 11: 8 12: 13 1998 1: 10 2: 7 3: 7 4: 11 5: 9 6: 13"),
    ("19961105", "FREQ=YEARLY;INTERVAL=4;BYMONTH=11;BYDAY=TU;BYMONTHDAY=2,3,4,5,6,7,8", "1996 11: 5 2000 11: 7 2004 11: 2"),
    ("19970904", "FREQ=MONTHLY;COUNT=3;BYDAY=TU,WE,TH;BYSETPOS=3", "1997 9: 4 10: 7 11: 6"),
    ("19970929", "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-2", "1997 9: 29 10: 30 11: 27 12: 30 1998 1: 29 2: 26 3: 30"),
    ("19970805", "FREQ=WEEKLY;INTERVAL=2;COUNT=4;BYDAY=TU,SU;WKST=MO", "1997 8: 5 10 19 24"),
    ("19970805", "FREQ=WEEKLY;INTERVAL=2;COUNT=4;BYDAY=TU,SU;WKST=SU", "1997 8: 5 17 19 31"),
    ("20070115", "FREQ=MONTHLY;BYMONTHDAY=15,30;COUNT=5", "2007 1: 15 30 2: 15 3: 15 30"),
    // Not in the standard, but in people's calendars.
    ("20240229", "FREQ=YEARLY", "2024 2: 29 2028 2: 29 2032 2: 29"),
    ("20260131", "FREQ=MONTHLY", "2026 1: 31 3: 31 5: 31 7: 31 8: 31 10: 31 12: 31"),
    ("20260107", "FREQ=WEEKLY;BYDAY=MO;COUNT=3", "2026 1: 7 12 19"),
];

#[test]
fn what_repeats_falls_on_the_days_that_the_standard_says() {
    for (start, rule, want) in STANDARD {
        let (mut y, mut m, mut days) = (0, 0, Vec::new());
        for w in want.split(' ') {
            match w.strip_suffix(':') {
                Some(x) => m = x.parse().unwrap(),
                None if w.len() == 4 => y = w.parse().unwrap(),
                None => days.push(when::day(y, m, w.parse().unwrap()).unwrap()),
            }
        }
        // One that ends has to end, so somebody looks far past the last one.
        let ends = rule.contains("COUNT") || rule.contains("UNTIL");
        let to = if ends { days.last().unwrap() + 4000 } else { *days.last().unwrap() };
        for line in [format!("DTSTART;VALUE=DATE:{start}"), format!("DTSTART;TZID=America/New_York:{start}T090000")] {
            // Midnight in UTC is still that day for a whole day, and the evening before for a meeting.
            if line.contains("DATE:") && rule.contains("T000000Z") { continue }
            let c = read(&file(&format!("BEGIN:VEVENT\n{line}\nRRULE:{rule}\nEND:VEVENT\n"))).unwrap();
            let got = |from: i64| c.between(from, to, &zone("America/New_York")).iter().map(|t| t.start.day).collect::<Vec<_>>();
            assert_eq!(got(days[0]), days, "{rule}");
            // It is the same when somebody begins to look in the middle.
            for d in &days[1..] {
                assert_eq!(got(*d), days[days.iter().position(|x| x == d).unwrap()..], "{rule}");
            }
        }
    }
}

#[test]
fn a_meeting_stays_at_nine_when_the_clocks_change() {
    // Outlook has names of its own for zones, and says what they mean. This one began in 1601.
    let c = read(&file("BEGIN:VTIMEZONE
        TZID:Central Europe Standard Time
        BEGIN:STANDARD
        DTSTART:16010101T030000
        TZOFFSETFROM:+0200
        TZOFFSETTO:+0100
        RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=10
        END:STANDARD
        BEGIN:DAYLIGHT
        DTSTART:16010101T020000
        TZOFFSETFROM:+0100
        TZOFFSETTO:+0200
        RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=3
        END:DAYLIGHT
        END:VTIMEZONE
        BEGIN:VEVENT
        SUMMARY:Outlook
        DTSTART;TZID=\"Central Europe Standard Time\":20260325T090000
        DTEND;TZID=\"Central Europe Standard Time\":20260325T093000
        RRULE:FREQ=WEEKLY;COUNT=3
        END:VEVENT
        BEGIN:VEVENT
        SUMMARY:Google
        DTSTART;TZID=America/New_York:20260304T090000
        DURATION:PT1H
        RRULE:FREQ=WEEKLY;COUNT=5
        END:VEVENT
        BEGIN:VEVENT
        SUMMARY:UTC
        DTSTART:20260325T080000Z
        RRULE:FREQ=WEEKLY;COUNT=2
        END:VEVENT
        BEGIN:VEVENT
        SUMMARY:Wall
        DTSTART:20260325T070000
        END:VEVENT
        BEGIN:VEVENT
        SUMMARY:Somewhere
        DTSTART;TZID=Middle Earth:20260325T060000
        END:VEVENT
        ")).unwrap();
    assert_eq!(on(&c, "20260301", "20260430"), [
        "20260304T1500-20260304T1600 Google", "20260311T1400-20260311T1500 Google", "20260318T1400-20260318T1500 Google",
        "20260325T0600 Somewhere", "20260325T0700 Wall", "20260325T0900 UTC", "20260325T0900-20260325T0930 Outlook", "20260325T1400-20260325T1500 Google",
        "20260401T0900-20260401T0930 Outlook", "20260401T1000 UTC", "20260401T1500-20260401T1600 Google", "20260408T0900-20260408T0930 Outlook",
    ]);
    // An hour that isn't there, and one that is there twice.
    let berlin = zone("Europe/Berlin");
    let at = |s: &str| moment(stamp(s).unwrap().0, &berlin);
    assert_eq!(at("20260329T023000"), at("20260329T033000"));
    assert_eq!(at("20261025T033000") - at("20261025T023000"), 7200);
    assert_eq!(at("20260701T120000"), stamp("20260701T100000Z").unwrap().0);
}

#[test]
fn one_of_many_is_moved_changed_or_taken_out() {
    let c = read(&file("BEGIN:VEVENT
        UID:a
        SUMMARY:Standup
        DTSTART;TZID=Europe/Berlin:20261201T090000
        DTEND;TZID=Europe/Berlin:20261201T091500
        RRULE:FREQ=DAILY;COUNT=6
        EXDATE;TZID=Europe/Berlin:20261202T090000
        EXDATE;VALUE=DATE:20261206
        RDATE;TZID=Europe/Berlin:20261210T100000
        END:VEVENT
        BEGIN:VEVENT
        UID:a
        SUMMARY:Standup\\, late
        RECURRENCE-ID:20261203T080000Z
        DTSTART;TZID=Europe/Berlin:20261203T110000
        END:VEVENT
        BEGIN:VEVENT
        UID:a
        STATUS:CANCELLED
        RECURRENCE-ID;TZID=Europe/Berlin:20261204T090000
        DTSTART;TZID=Europe/Berlin:20261204T090000
        END:VEVENT
        BEGIN:VEVENT
        UID:b
        SUMMARY:Away
        DTSTART;VALUE=DATE:20261230
        DTEND;VALUE=DATE:20270103
        END:VEVENT
        BEGIN:VEVENT
        UID:c
        SUMMARY:Called off
        STATUS:CANCELLED
        DTSTART:20261201T090000Z
        END:VEVENT
        ")).unwrap();
    assert_eq!(on(&c, "20261201", "20261231"), [
        "20261201T0900-20261201T0915 Standup", "20261203T1100 Standup, late", "20261205T0900-20261205T0915 Standup", "20261210T1000-20261210T1015 Standup", "20261230-20270102 Away",
    ]);
    // It is still going on when somebody looks at January.
    assert_eq!(on(&c, "20270101", "20270131"), ["20261230-20270102 Away"]);
}

#[test]
fn words_people_and_the_room_are_read_as_they_were_written() {
    let long = "Zażółć gęślą jaźń ".repeat(8);
    // Lines are cut after 75 bytes, here in the middle of letters.
    let line = format!("SUMMARY:{}\\nand more\\; \\\\ \\, end", long.trim());
    let mut cut = Vec::new();
    for (i, b) in line.bytes().enumerate() {
        if i > 0 && i % 74 == 0 { cut.extend(b"\r\n ") }
        cut.push(b);
    }
    let mut all = b"\xef\xbb\xbfBEGIN:VCALENDAR\r\nX-WR-CALNAME:Work\\, mostly\r\nBEGIN:VEVENT\r\nDTSTART:20261228T090000Z\r\n".to_vec();
    all.extend(cut);
    all.extend("\r\nLOCATION:https://meet.google.com/abc-defg-hij\r\nORGANIZER;CN=\"Kovač, Ana\":mailto:ana@example.com\r\nATTENDEE;PARTSTAT=ACCEPTED;CN=\"Kovač, Ana\":mailto:ana@example.com\r\nATTENDEE:MAILTO:bo@example.com\r\nATTENDEE;CUTYPE=ROOM;CN=Big room:mailto:room@example.com\r\nBEGIN:VALARM\r\nSUMMARY:Not this\r\nDTSTART:19700101T000000Z\r\nEND:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR".bytes());
    let c = read(&all).unwrap();
    let e = &c.events[0];
    assert_eq!(c.name.as_deref(), Some("Work, mostly"));
    assert_eq!(e.title, format!("{} and more; \\ , end", long.trim()));
    assert_eq!(e.who, ["Kovač, Ana", "bo@example.com"]);
    assert_eq!((e.join.as_deref(), e.place.as_str()), (Some("https://meet.google.com/abc-defg-hij"), ""));
    for (s, want) in [("Join: https://us02web.zoom.us/j/123?pwd=a.b, or call", Some("https://us02web.zoom.us/j/123?pwd=a.b")), ("<a href=\"https://teams.microsoft.com/l/x\">Join</a>", Some("https://teams.microsoft.com/l/x")),
        ("https://zoom.us.evil.example/j/1", None), ("https://zoom.us@evil.example/", None), ("https://evilzoom.us/j", None), ("http://zoom.us/j/1", None), ("https://example.com https://zoom.us/j/2", Some("https://zoom.us/j/2"))] {
        assert_eq!(meeting(s).as_deref(), want, "{s}");
    }
}

#[test]
fn what_is_broken_is_left_out_and_nothing_else() {
    for s in ["", "<!doctype html><html>", "BEGIN:VCARD\nEND:VCARD", "\0\0", "BEGIN"] {
        assert!(read(s.as_bytes()).is_none(), "{s}");
    }
    let c = read(&file("END:VEVENT
        END:VCALENDAR
        :
        ;;;=:
        BEGIN:VEVENT
        SUMMARY:No start
        END:VEVENT
        BEGIN:VEVENT
        SUMMARY:Bad start
        DTSTART:20261331T990000
        END:VEVENT
        BEGIN:VEVENT
        SUMMARY:Bad rule
        DTSTART;VALUE=DATE:20261228
        DTEND;VALUE=DATE:20250101
        RRULE:FREQ=HOURLY;INTERVAL=0;BYDAY=XX,é,9999999999999999999MO
        END:VEVENT
        BEGIN:VEVENT
        SUMMARY:Never
        DTSTART;VALUE=DATE:20261229
        RRULE:FREQ=MONTHLY;BYMONTHDAY=31;BYMONTH=2;COUNT=5
        END:VEVENT
        BEGIN:VEVENT
        SUMMARY:Very long
        DTSTART:20261230T100000Z
        DURATION:P99999999999999999999W
        END:VEVENT
        BEGIN:VEVENT
        SUMMARY:Very old
        DTSTART;VALUE=DATE:00010101
        RRULE:FREQ=YEARLY;BYMONTH=12;BYMONTHDAY=31
        END:VEVENT
        BEGIN:VEVENT
        SUMMARY:Cut off")).unwrap();
    assert_eq!(on(&c, "20261201", "20270101"), ["20261228 Bad rule", "20261229 Never", "20261230T1100 Very long", "20261231 Very old"]);
    // Whatever is in it, it ends, and soon.
    let words = ["BEGIN:VEVENT", "END:VEVENT", "BEGIN:VTIMEZONE", "END:VTIMEZONE", "BEGIN:DAYLIGHT", "END:DAYLIGHT", "TZID:x", "TZOFFSETFROM:-9959", "TZOFFSETTO:+9959", "DTSTART;TZID=x:99991231T235959", "DTSTART:00010101T000000", "DTSTART;VALUE=DATE:20260101",
        "DTEND;VALUE=DATE:99991231", "DURATION:P999999W", "RRULE:FREQ=DAILY", "RRULE:FREQ=YEARLY;INTERVAL=9999;BYSETPOS=-366;BYDAY=-53SU", "RRULE:FREQ=MONTHLY;BYDAY=5MO,-5TU;BYSETPOS=2", "RRULE:FREQ=WEEKLY;COUNT=999999999;BYDAY=SU,MO", "EXDATE:20260101T000000Z", "RECURRENCE-ID:x", " folded", "\"", "é:é;é=é"];
    let mut n = 7u64;
    let from = std::time::Instant::now();
    for _ in 0..3000 {
        let lines: Vec<&str> = (0..12).map(|_| {
            n = n.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            words[(n >> 33) as usize % words.len()]
        }).collect();
        let c = read(format!("BEGIN:VCALENDAR\nBEGIN:VEVENT\n{}\nEND:VEVENT\n", lines.join("\n")).as_bytes()).unwrap();
        assert!(c.between(day("20250101"), day("20280101"), &|_| 3600).len() < MOST * 2);
    }
    assert!(from.elapsed().as_secs() < 20, "{:?}", from.elapsed());
}
