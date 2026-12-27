//! Offline transfer: a Wi-Fi Direct "legacy" access point hosted by this PC,
//! so a phone can join it like a normal Wi-Fi network without any router.

use windows::Devices::WiFiDirect::{WiFiDirectAdvertisementPublisher, WiFiDirectAdvertisementPublisherStatus as Status};
use windows::Security::Credentials::PasswordCredential;
use windows::core::HSTRING;

pub struct Hotspot {
    publisher: WiFiDirectAdvertisementPublisher,
    pub ssid: String,
    pub pass: String,
}

/// The PC's address on its own Wi-Fi Direct network.
pub const HOST_IP: std::net::Ipv4Addr = std::net::Ipv4Addr::new(192, 168, 137, 1);

impl Hotspot {
    /// Starts the network and waits until it is really on the air. Takes up to
    /// a few seconds, so it runs away from the window's thread.
    pub fn start(en: bool) -> Result<Self, String> {
        let key = crate::transfer::random_key(4);
        let ssid = format!("DIRECT-Wisp-{}", &key[..4].to_ascii_uppercase());
        let pass = crate::transfer::random_key(5);
        let run = || -> windows::core::Result<WiFiDirectAdvertisementPublisher> {
            let publisher = WiFiDirectAdvertisementPublisher::new()?;
            let adv = publisher.Advertisement()?;
            adv.SetIsAutonomousGroupOwnerEnabled(true)?;
            let legacy = adv.LegacySettings()?;
            legacy.SetIsEnabled(true)?;
            legacy.SetSsid(&HSTRING::from(ssid.as_str()))?;
            let cred = PasswordCredential::new()?;
            cred.SetPassword(&HSTRING::from(pass.as_str()))?;
            legacy.SetPassphrase(&cred)?;
            publisher.Start()?;
            Ok(publisher)
        };
        let cannot = || crate::island::model::l(en, "This PC's Wi-Fi cannot host a network, or Wi-Fi is off", "Wi-Fi PC ini tidak bisa membuat jaringan, atau sedang mati").to_string();
        let publisher = run().map_err(|_| cannot())?;
        for _ in 0..40 {
            match publisher.Status() {
                Ok(Status::Started) => return Ok(Self { publisher, ssid, pass }),
                Ok(Status::Aborted) | Err(_) => return Err(cannot()),
                _ => std::thread::sleep(std::time::Duration::from_millis(100)),
            }
        }
        let _ = publisher.Stop();
        Err(cannot())
    }
}

impl Drop for Hotspot {
    fn drop(&mut self) {
        let _ = self.publisher.Stop();
    }
}
