//! why: yt-dlp把登录、年龄与会员限制都塞进stderr，这里把措辞归纳成可分开处理的几种情形。

use crate::error::SignIn;

// why: 只认yt-dlp自己写的错误行，警告行里也可能出现sign in字样，误判会把别的失败说成要cookie。
const ERROR_MARKERS: [&str; 2] = ["ERROR:", "requires authentication"];

// why: JS挑战失败是版本或运行时问题，靠补cookie解决不了，先排除掉免得把人引到错误方向。
const CHALLENGE: [&str; 4] = [
    "n challenge solving failed",
    "challenge solver",
    "the page needs to be reloaded",
    "jsc:",
];

const BOT_CHECK: [&str; 3] = [
    "sign in to confirm you",
    "not a bot",
    "confirm you're not a bot",
];

const AGE: [&str; 4] = [
    "confirm your age",
    "age-restricted",
    "inappropriate for some users",
    "age restricted",
];

const MEMBERS: [&str; 5] = [
    "members-only",
    "members only",
    "join this channel",
    "channel subscription",
    "sponsor-only",
];

const PRIVATE: [&str; 3] = [
    "this video is private",
    "private video",
    "removed by the uploader",
];

const GENERIC: [&str; 5] = [
    "login required",
    "sign in",
    "use --cookies",
    "cookies for the authentication",
    "authenticated",
];

/// why: 只看错误行的措辞来归类，认不出时返回None，让原有退出异常照旧透出，不吞掉真实原因。
pub fn classify(stderr: &str) -> Option<SignIn> {
    if challenge_failed(stderr) {
        return None;
    }
    let joined: String = stderr
        .lines()
        .filter(|line| ERROR_MARKERS.iter().any(|marker| line.contains(marker)))
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join("\n");
    if joined.is_empty() {
        return None;
    }
    Some(if hit(&joined, &AGE) {
        SignIn::Age
    } else if hit(&joined, &BOT_CHECK) {
        SignIn::BotCheck
    } else if hit(&joined, &MEMBERS) {
        SignIn::Members
    } else if hit(&joined, &PRIVATE) {
        SignIn::Private
    } else if hit(&joined, &GENERIC) {
        SignIn::Generic
    } else {
        return None;
    })
}

/// why: 该失败条目与cookie无关，调用方据此给出升级yt-dlp或补JS运行时的提示。
pub fn challenge_failed(stderr: &str) -> bool {
    let lowered = stderr.to_lowercase();
    CHALLENGE.iter().any(|needle| lowered.contains(needle))
}

fn hit(text: &str, needles: &[&str]) -> bool {
    needles.iter().any(|needle| text.contains(needle))
}

#[cfg(test)]
mod tests {
    use super::{challenge_failed, classify};
    use crate::error::SignIn;

    // why: 实测输出里警告行在前、错误行在后，确认只凭错误行就能归类。
    const BOT: &str = concat!(
        "WARNING: [youtube] No title found in player responses; falling back to title from initial data.\n",
        "ERROR: [youtube] T0TaUuzlRJk: Sign in to confirm you're not a bot. Use --cookies-from-browser or --cookies for the authentication. See  https://example.invalid  for how to manually pass cookies.\n",
    );

    // why: 实测的挑战失败输出，混着 deno 堆栈与提示行，确认这类失败不会被当成登录问题。
    const CHALLENGE_FAILURE: &str = concat!(
        "ERROR: [youtube] T0TaUuzlRJk: eno$stdin.js:58:6295\n",
        "         input = NChallengeInput(player_url='https://example.invalid/base.js')\n",
        "WARNING: [youtube] T0TaUuzlRJk: n challenge solving failed: Some formats may be missing.\n",
        "ERROR: [youtube] T0TaUuzlRJk: The page needs to be reloaded.\n",
    );

    #[test]
    fn recognises_the_bot_check_after_a_warning() {
        assert_eq!(classify(BOT), Some(SignIn::BotCheck));
    }

    #[test]
    fn keeps_challenge_failures_out_of_the_sign_in_bucket() {
        assert!(challenge_failed(CHALLENGE_FAILURE));
        assert_eq!(classify(CHALLENGE_FAILURE), None);
    }

    #[test]
    fn tells_age_and_membership_apart() {
        let age = "ERROR: [youtube] abc: Sign in to confirm your age. This video may be inappropriate for some users.\n";
        assert_eq!(classify(age), Some(SignIn::Age));
        let members =
            "ERROR: [youtube] abc: Join this channel to get access to members-only content\n";
        assert_eq!(classify(members), Some(SignIn::Members));
    }

    #[test]
    fn recognises_a_private_video() {
        let private =
            "ERROR: [youtube] abc: Private video. Sign in if you've been granted access\n";
        assert_eq!(classify(private), Some(SignIn::Private));
    }

    #[test]
    fn leaves_unrelated_failures_alone() {
        assert_eq!(classify("ERROR: [youtube] abc: Video unavailable\n"), None);
        assert_eq!(
            classify("WARNING: [youtube] Sign in to confirm you're not a bot\n"),
            None
        );
        assert_eq!(classify(""), None);
    }
}
