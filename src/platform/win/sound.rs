//! Plays the sounds of `crate::sound` through Windows. The samples live only
//! while they are heard.

use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_LOOP, SND_MEMORY, SND_NODEFAULT};

use super::util::clock;

#[derive(Default)]
pub struct Player {
    /// What Windows reads from right now.
    wav: Option<Vec<u8>>,
    /// When it is over; None while it repeats.
    until: Option<f64>,
    ringing: bool,
}

impl Player {
    fn play(&mut self, wav: Vec<u8>, repeat: bool) {
        self.stop();
        let flags = SND_MEMORY | SND_ASYNC | SND_NODEFAULT | if repeat { SND_LOOP } else { 0 };
        self.until = (!repeat).then(|| clock() + crate::sound::seconds(&wav) + 1.0);
        // The buffer of a Vec stays where it is when the Vec moves.
        unsafe { PlaySoundW(wav.as_ptr().cast(), std::ptr::null_mut(), flags) };
        self.wav = Some(wav);
    }

    fn stop(&mut self) {
        if self.wav.is_some() {
            // Returns when nothing reads the samples any more.
            unsafe { PlaySoundW(std::ptr::null(), std::ptr::null_mut(), 0) };
            self.wav = None;
            self.until = None;
        }
    }

    /// The end of a timer part; an alarm is more important.
    pub fn once(&mut self, tone: &str) {
        if !self.ringing {
            self.play(crate::sound::done(tone), false);
        }
    }

    /// Starts or ends the alarm.
    pub fn alarm(&mut self, on: bool, tone: &str) {
        if on != self.ringing {
            self.ringing = on;
            if on {
                self.play(crate::sound::alarm(tone), true);
            } else {
                self.stop();
            }
        }
    }

    /// Gives the memory of a sound back once it was heard.
    pub fn tidy(&mut self) {
        if self.until.is_some_and(|t| clock() > t) {
            self.stop();
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop();
    }
}
