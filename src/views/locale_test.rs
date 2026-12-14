use super::*;
#[test]
fn weighted_language_selection() {
    assert_eq!(preferred_language("vi-VN, en;q=0.5"), "vi");
    assert_eq!(preferred_language("vi;q=0,en"), "en");
    assert_eq!(preferred_language("fr, vi;q=0.3,en;q=0.9"), "en");
    assert_eq!(preferred_language("fr"), "en");
}
#[tokio::test]
async fn local_time_keeps_date_fields_utc() {
    ZONE.scope(Cell::new(&[]), async {
        for zone in crate::models::user_prefs::CURATED_TIMEZONES {
            set_zone(zone);
            assert!(!ZONE.with(Cell::get).is_empty());
        }
        set_zone("Asia/Ho_Chi_Minh");
        assert_eq!(
            crate::views::format_timestamp(86400 - 1),
            "1970-01-02 07:59"
        );
        assert_eq!(crate::views::format_date(86400 - 1), "1970-01-01");
        assert_eq!(
            crate::views::format_timestamp(1709209800),
            "2024-02-29 19:30"
        );
        set_zone("America/New_York");
        assert_eq!(
            crate::views::format_timestamp(1710053999),
            "2024-03-10 01:59"
        );
        assert_eq!(
            crate::views::format_timestamp(1710054000),
            "2024-03-10 03:00"
        );
        set_zone("unknown");
        assert_eq!(wall_time(500), 500);
    })
    .await;
}
