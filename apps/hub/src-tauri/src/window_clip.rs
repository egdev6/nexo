//! Physical geometry and settings for the independent Windows content backdrop.
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Clip {
    pub width: u32,
    pub height: u32,
    pub x: u32,
    pub y: u32,
    pub content_width: u32,
    pub content_height: u32,
}

impl Clip {
    pub(crate) fn validate(&self) -> Result<(), String> {
        const MAX: u32 = 1_000_000;
        if self.width == 0
            || self.height == 0
            || self.width > MAX
            || self.height > MAX
            || self.y == 0
            || self.content_width == 0
            || self.content_height == 0
            || self
                .x
                .checked_add(self.content_width)
                .is_none_or(|right| right > self.width)
            || self
                .y
                .checked_add(self.content_height)
                .is_none_or(|bottom| bottom > self.height)
        {
            return Err("Invalid content backdrop geometry".into());
        }
        Ok(())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum GeometryMatch {
    Current,
    Stale,
    UnexpectedFrame,
}

pub(crate) fn geometry_match(
    clip: &Clip,
    client: (u32, u32),
    outer: (u32, u32),
    visible: bool,
) -> GeometryMatch {
    if visible && client != outer {
        return GeometryMatch::UnexpectedFrame;
    }
    let actual = if visible { client } else { outer };
    if (clip.width, clip.height) == actual {
        GeometryMatch::Current
    } else {
        GeometryMatch::Stale
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Target {
    Main,
    QuickActions,
}

impl Target {
    pub(crate) fn from_label(label: &str) -> Option<Self> {
        match label {
            "main" => Some(Self::Main),
            crate::quick_actions::LABEL => Some(Self::QuickActions),
            _ => None,
        }
    }

    pub(crate) fn radius(self, clip: &Clip) -> Result<f32, String> {
        clip.validate()?;
        match self {
            Self::Main => Ok(0.0),
            Self::QuickActions if clip.content_width == clip.content_height => {
                Ok(clip.content_width as f32 * 0.5)
            }
            Self::QuickActions => Err("Invalid circular backdrop geometry".into()),
        }
    }
}

pub(crate) fn may_create_layer(label: &str, closing: bool) -> bool {
    !closing && Target::from_label(label).is_some()
}

pub(crate) fn physical_sigma(blur: u8, opacity: u8, scale: f64) -> Result<Option<f32>, String> {
    if blur > 40 || opacity > 100 || !scale.is_finite() || scale <= 0.0 {
        return Err("Invalid backdrop settings or DPI".into());
    }
    if blur == 0 || opacity == 100 {
        return Ok(None);
    }
    let sigma = (f64::from(blur) * scale) as f32;
    if !sigma.is_finite() || sigma <= 0.0 {
        return Err("Invalid backdrop settings or DPI".into());
    }
    Ok(Some(sigma))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip() -> Clip {
        Clip {
            width: 600,
            height: 1000,
            x: 0,
            y: 175,
            content_width: 600,
            content_height: 825,
        }
    }

    #[test]
    fn accepts_physical_content_geometry_and_camel_case_ipc() {
        let from_ipc: Clip = serde_json::from_str(
            r#"{"width":600,"height":1000,"x":0,"y":175,"contentWidth":600,"contentHeight":825}"#,
        )
        .unwrap();
        assert_eq!(from_ipc, clip());
        assert_eq!(from_ipc.validate(), Ok(()));
    }

    #[test]
    fn rejects_empty_unbounded_or_outside_content_without_overflow() {
        for bad in [
            Clip { width: 0, ..clip() },
            Clip {
                height: 1_000_001,
                ..clip()
            },
            Clip {
                content_width: 0,
                ..clip()
            },
            Clip {
                content_height: 0,
                ..clip()
            },
            Clip {
                y: 0,
                content_height: 1000,
                ..clip()
            },
            Clip { x: 1, ..clip() },
            Clip { y: 176, ..clip() },
            Clip {
                x: u32::MAX,
                ..clip()
            },
            Clip {
                y: u32::MAX,
                ..clip()
            },
        ] {
            assert!(bad.validate().is_err(), "accepted {bad:?}");
        }
    }

    #[test]
    fn hidden_provisional_client_is_allowed_but_shown_frames_and_stale_sizes_are_not() {
        let shape = clip();
        assert_eq!(
            geometry_match(&shape, (580, 950), (600, 1000), false),
            GeometryMatch::Current
        );
        assert_eq!(
            geometry_match(&shape, (600, 1000), (600, 1000), true),
            GeometryMatch::Current
        );
        assert_eq!(
            geometry_match(&shape, (601, 1000), (601, 1000), true),
            GeometryMatch::Stale
        );
        assert_eq!(
            geometry_match(&shape, (580, 950), (600, 1000), true),
            GeometryMatch::UnexpectedFrame
        );
        assert_eq!(
            geometry_match(&shape, (580, 950), (601, 1000), false),
            GeometryMatch::Stale
        );
    }

    #[test]
    fn only_main_and_quick_actions_can_create_layers_and_never_during_shutdown() {
        for label in ["main", "quick-actions"] {
            assert!(may_create_layer(label, false), "{label}");
            assert!(!may_create_layer(label, true), "{label}");
        }
        for label in ["widget", "detail", "settings", "", "arbitrary-hwnd"] {
            assert!(!may_create_layer(label, false));
        }
    }

    #[test]
    fn computes_a_half_diameter_radius_only_for_the_widget_circle() {
        let circle = Clip {
            x: 249,
            y: 449,
            content_width: 101,
            content_height: 101,
            ..clip()
        };
        assert_eq!(Target::QuickActions.radius(&circle), Ok(50.5));
        assert_eq!(Target::Main.radius(&circle), Ok(0.0));
        assert_eq!(Target::Main.radius(&clip()), Ok(0.0));
        assert_eq!(
            Target::QuickActions.radius(&clip()),
            Err("Invalid circular backdrop geometry".into())
        );
        assert_eq!(
            Target::QuickActions.radius(&Clip { x: 501, ..circle }),
            Err("Invalid content backdrop geometry".into())
        );
    }

    #[test]
    fn settings_map_css_blur_to_physical_sigma_and_disable_invisible_blur() {
        assert_eq!(physical_sigma(0, 60, 1.25), Ok(None));
        assert_eq!(physical_sigma(40, 100, 1.25), Ok(None));
        for (blur, scale, expected) in [
            (1, 1.0, 1.0),
            (12, 1.25, 15.0),
            (40, 1.5, 60.0),
            (12, 1.25, 15.0),
        ] {
            assert_eq!(physical_sigma(blur, 60, scale), Ok(Some(expected)));
        }
        for (blur, opacity, scale) in [
            (41, 60, 1.0),
            (1, 101, 1.0),
            (1, 60, 0.0),
            (1, 60, -1.0),
            (1, 60, f64::NAN),
            (1, 60, f64::INFINITY),
            (1, 60, f64::MAX),
            (1, 60, f64::MIN_POSITIVE),
        ] {
            assert!(physical_sigma(blur, opacity, scale).is_err());
        }
    }
}
