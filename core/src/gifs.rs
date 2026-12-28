use crate::peek::{Spot, get, percent};
use crate::sticker::LARGEST_STICKER;
use anyhow::{Context, Result};
use serde_json::Value;
use std::time::Duration;
use tokio::time::timeout;

const KEY: Option<&str> = option_env!("TINCAN_KLIPY");
const ASKED: &str = "api.klipy.com";
const HOME: &str = ".klipy.com";
const PATIENCE: Duration = Duration::from_secs(15);
const LARGEST: u64 = 3 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sort {
    Gifs,
    Stickers,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gif {
    pub title: String,
    pub link: String,
    pub small: String,
}

fn key() -> Option<&'static str> {
    KEY.filter(|key| !key.is_empty())
}

pub fn has_gifs() -> bool {
    key().is_some()
}

pub fn is_gif(text: &str) -> bool {
    let Some((host, path)) = text.trim().strip_prefix("https://").and_then(|rest| rest.split_once('/')) else {
        return false;
    };
    let is_name = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-');
    let is_one = !path.contains(char::is_whitespace);
    is_one
        && host.ends_with(HOME)
        && host.bytes().all(is_name)
        && path.split('?').next().unwrap_or("").ends_with(".gif")
}

pub fn gist(text: &str) -> &str {
    if is_gif(text) { "GIF" } else { text }
}

pub async fn find(sort: Sort, words: &str) -> Result<Vec<Gif>> {
    let key = key().context("this Tincan was built without a key for GIFs")?;
    let (shelf, largest) = match sort {
        Sort::Gifs => ("gifs", LARGEST),
        Sort::Stickers => ("stickers", LARGEST_STICKER),
    };
    let ways = "per_page=24&content_filter=medium&format_filter=gif";
    let path = match words {
        "" => format!("api/v1/{key}/{shelf}/trending?{ways}"),
        words => {
            let words = percent(words, |byte| byte.is_ascii_alphanumeric());
            format!("api/v1/{key}/{shelf}/search?{ways}&q={words}")
        }
    };
    let (_, _, body) = timeout(PATIENCE, get(Spot { host: ASKED.into(), path })).await??;
    read(&body, largest)
}

fn read(body: &[u8], largest: u64) -> Result<Vec<Gif>> {
    let answer: Value = serde_json::from_slice(body)?;
    let found = answer["data"]["data"].as_array().context("the answer holds no GIFs")?;
    Ok(found.iter().filter_map(|told| gif(told, largest)).collect())
}

fn gif(told: &Value, largest: u64) -> Option<Gif> {
    let first = |sizes: [&str; 3]| {
        let mut files = sizes.into_iter().map(|size| &told["file"][size]["gif"]);
        files.find_map(|file| {
            let is_light = file["size"].as_u64().is_none_or(|size| size <= largest);
            file["url"].as_str().filter(|link| is_light && is_gif(link)).map(str::to_owned)
        })
    };
    Some(Gif {
        title: told["title"].as_str().unwrap_or_default().chars().take(100).collect(),
        link: first(["md", "sm", "xs"])?,
        small: first(["xs", "sm", "md"])?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_link_to_a_gif_and_nothing_else_is_shown_as_one() {
        assert!(is_gif("https://static.klipy.com/ii/ab/um0L4dFH.gif"));
        assert_eq!(gist(" https://static1.klipy.com/a.gif\n"), "GIF");
        for text in [
            "look https://static.klipy.com/a.gif",
            "https://static.klipy.com/a.gif look",
            "https://static.klipy.com/a.html",
            "https://static.klipy.com@evil.example/a.gif",
            "https://evil.example?x=.klipy.com/a.gif",
            "https://notklipy.com/a.gif",
            "http://static.klipy.com/a.gif",
        ] {
            assert_eq!(gist(text), text);
        }
    }

    #[test]
    fn what_was_found_keeps_its_order_and_leaves_out_what_is_no_gif() {
        let file = |name: &str, size: u64| {
            format!(r#"{{"gif":{{"url":"https://static.klipy.com/{name}.gif","width":9,"height":9,"size":{size}}}}}"#)
        };
        let body = format!(
            r#"{{"result":true,"data":{{"data":[
                {{"title":"Hello","file":{{"md":{},"sm":{}}}}},
                {{"type":"ad","content":"<b>Buy</b>"}},
                {{"title":"Large","file":{{"md":{},"sm":{},"xs":{}}}}}
            ]}}}}"#,
            file("hello-md", 900),
            file("hello-sm", 300),
            file("large-md", LARGEST + 1),
            file("large-sm", 300),
            file("large-xs", 100),
        );
        let link = |name: &str| format!("https://static.klipy.com/{name}.gif");
        assert_eq!(
            read(body.as_bytes(), LARGEST).unwrap(),
            [
                Gif { title: "Hello".into(), link: link("hello-md"), small: link("hello-sm") },
                Gif { title: "Large".into(), link: link("large-sm"), small: link("large-xs") },
            ]
        );
        let stickers = read(body.as_bytes(), 500).unwrap();
        assert_eq!(stickers[0].link, link("hello-sm"));
        assert!(read(br#"{"result":false}"#, LARGEST).is_err());
    }
}
