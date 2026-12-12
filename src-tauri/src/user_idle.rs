//! Когда человек в последний раз трогал ввод этой машины.
//!
//! Отвечает система: своего счётчика у приложения из строки меню нет.
//! `None` - «спросить не у кого» (не macOS, отказ вызова); файл окон тогда
//! публикуется без `lastInputAt`.

use std::time::Duration;

/// Сколько прошло с последнего ввода человека на этой машине.
#[cfg(target_os = "macos")]
pub fn since_input() -> Option<Duration> {
    // Голым `extern`, а не крейтом: вопрос в одну функцию.
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(state: i32, event_type: u32) -> f64;
    }
    // 1 - `kCGEventSourceStateHIDSystemState`: отметка самой системы ввода, а
    // не своего события приложения. `kCGAnyInputEventType` (0xFFFFFFFF) -
    // «любое»: считать надо и клавиши, и мышь, и трекпад.
    let secs = unsafe { CGEventSourceSecondsSinceLastEventType(1, 0xFFFF_FFFF) };
    // `from_secs_f64` на отрицательном и бесконечном паникует.
    (secs.is_finite() && secs >= 0.0).then(|| Duration::from_secs_f64(secs))
}

/// Сколько прошло с последнего ввода человека на этой машине.
#[cfg(not(target_os = "macos"))]
pub fn since_input() -> Option<Duration> {
    None
}

#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    #[test]
    fn a_system_without_the_mark_gives_none() {
        assert_eq!(super::since_input(), None);
    }
}
