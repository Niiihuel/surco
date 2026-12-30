//! DASH MPD parsing and segment URL expansion for Tidal audio manifests.

use std::collections::HashMap;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::{Error, Result};

const MAX_SEGMENTS: usize = 20_000;

pub(super) struct DashPlan {
    pub init_url: Option<String>,
    pub segment_urls: Vec<String>,
    pub flac: bool,
}

impl DashPlan {
    pub fn all_urls(&self) -> Vec<String> {
        let mut all =
            Vec::with_capacity(self.segment_urls.len() + usize::from(self.init_url.is_some()));
        if let Some(init) = &self.init_url {
            all.push(init.clone());
        }
        all.extend(self.segment_urls.iter().cloned());
        all
    }
}

struct Node {
    name: String,
    attrs: HashMap<String, String>,
    text: String,
    children: Vec<Node>,
}

fn local_name(raw: &[u8]) -> String {
    let text = String::from_utf8_lossy(raw);
    text.rsplit(':').next().unwrap_or(&text).to_owned()
}

fn node_from(start: &BytesStart<'_>) -> Node {
    let mut attrs = HashMap::new();
    for attr in start.attributes() {
        let Ok(attr) = attr else { continue };
        let key = local_name(attr.key.as_ref());
        let value = attr
            .unescape_value()
            .map(|v| v.into_owned())
            .unwrap_or_else(|_| String::from_utf8_lossy(attr.value.as_ref()).into_owned());
        attrs.insert(key, value);
    }
    Node {
        name: local_name(&start.name().as_ref()),
        attrs,
        text: String::new(),
        children: Vec::new(),
    }
}

fn xml_tree(xml: &str) -> Result<Node> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut stack = vec![Node {
        name: String::new(),
        attrs: HashMap::new(),
        text: String::new(),
        children: Vec::new(),
    }];
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => stack.push(node_from(&e)),
            Ok(Event::Empty(e)) => {
                let node = node_from(&e);
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(node);
                }
            }
            Ok(Event::End(_)) => {
                if stack.len() > 1 {
                    if let Some(node) = stack.pop() {
                        if let Some(parent) = stack.last_mut() {
                            parent.children.push(node);
                        }
                    }
                }
            }
            Ok(Event::Text(t)) => {
                if let Ok(text) = t.xml_content() {
                    if let Some(node) = stack.last_mut() {
                        if !node.text.is_empty() {
                            node.text.push(' ');
                        }
                        node.text.push_str(text.trim());
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => return Err(Error::Data("Invalid DASH manifest XML".into())),
            _ => {}
        }
    }
    Ok(stack.into_iter().next().unwrap_or(Node {
        name: String::new(),
        attrs: HashMap::new(),
        text: String::new(),
        children: Vec::new(),
    }))
}

impl Node {
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.get(name).map(String::as_str)
    }

    fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }
}

struct Candidate<'a> {
    rep: &'a Node,
    adaptation: &'a Node,
    period: &'a Node,
    mpd: &'a Node,
}

impl<'a> Candidate<'a> {
    fn child(&self, name: &str) -> Option<&'a Node> {
        self.rep.child(name).or_else(|| self.adaptation.child(name))
    }

    fn base_url(&self) -> Option<String> {
        self.rep
            .child("BaseURL")
            .or_else(|| self.adaptation.child("BaseURL"))
            .or_else(|| self.period.child("BaseURL"))
            .or_else(|| self.mpd.child("BaseURL"))
            .map(|n| n.text.trim().to_owned())
            .filter(|s| !s.is_empty())
    }

    fn codecs_lower(&self) -> String {
        self.rep.attr("codecs").unwrap_or("").to_ascii_lowercase()
    }

    fn is_audio(&self) -> bool {
        let mime = format!(
            "{} {}",
            self.rep.attr("mimeType").unwrap_or(""),
            self.rep.attr("contentType").unwrap_or("")
        )
        .to_ascii_lowercase();
        let codecs = self.codecs_lower();
        if mime.contains("video/") || mime.contains(" video") {
            return false;
        }
        !["avc1", "avc3", "hev1", "hvc1", "vp09", "vp08", "av01"]
            .iter()
            .any(|prefix| codecs.starts_with(prefix))
    }
}

fn resolve_url(base: Option<&str>, target: &str) -> String {
    if target.starts_with("http://") || target.starts_with("https://") {
        return target.to_owned();
    }
    let Some(base) = base.filter(|b| !b.is_empty()) else {
        return target.to_owned();
    };
    if target.starts_with('/') {
        if let Some(scheme_end) = base.find("://") {
            let authority_end = base[scheme_end + 3..]
                .find('/')
                .map(|i| scheme_end + 3 + i)
                .unwrap_or(base.len());
            return format!("{}{target}", &base[..authority_end]);
        }
        return target.to_owned();
    }
    if base.ends_with('/') {
        format!("{base}{target}")
    } else if base
        .rsplit('/')
        .next()
        .is_some_and(|last| last.contains('.'))
    {
        match base.rfind('/') {
            Some(slash) => format!("{}{target}", &base[..=slash]),
            None => target.to_owned(),
        }
    } else {
        format!("{base}/{target}")
    }
}

fn format_value(value: u64, spec: &str) -> Result<String> {
    if spec.is_empty() {
        return Ok(value.to_string());
    }
    let digits = spec
        .strip_suffix('d')
        .ok_or_else(|| Error::Data("Unsupported DASH number format".into()))?;
    let (zero_pad, width_digits) = match digits.strip_prefix('0') {
        Some(rest) => (true, rest),
        None => (false, digits),
    };
    let width: usize = if width_digits.is_empty() {
        0
    } else {
        width_digits
            .parse()
            .map_err(|_| Error::Data("Invalid DASH number width".into()))?
    };
    if width > 64 {
        return Err(Error::Data("DASH number width is too large".into()));
    }
    if zero_pad {
        Ok(format!("{value:0width$}"))
    } else {
        Ok(format!("{value:width$}"))
    }
}

fn expand_template(template: &str, rep_id: &str, number: u64, time: u64) -> Result<String> {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('$') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        if let Some(after_dollar) = after.strip_prefix('$') {
            out.push('$');
            rest = after_dollar;
            continue;
        }
        let close = after
            .find('$')
            .ok_or_else(|| Error::Data("Unclosed `$` in DASH template".into()))?;
        let expr = &after[..close];
        let (name, format) = expr.split_once('%').map_or((expr, ""), |(n, f)| (n, f));
        let value = match name {
            "RepresentationID" => {
                if !format.is_empty() {
                    return Err(Error::Data("Unexpected format on RepresentationID".into()));
                }
                rep_id.to_owned()
            }
            "Number" => format_value(number, format)?,
            "Time" => format_value(time, format)?,
            _ => {
                return Err(Error::Data(format!(
                    "Unsupported DASH placeholder `${expr}$`"
                )));
            }
        };
        out.push_str(&value);
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

fn iso8601_seconds(text: &str) -> Option<f64> {
    let body = text.strip_prefix("PT")?;
    let mut total = 0.0;
    let mut number = String::new();
    for ch in body.chars() {
        if ch.is_ascii_digit() || ch == '.' {
            number.push(ch);
            continue;
        }
        let value: f64 = number.parse().ok()?;
        number.clear();
        match ch {
            'H' => total += value * 3600.0,
            'M' => total += value * 60.0,
            'S' => total += value,
            _ => return None,
        }
    }
    number.is_empty().then_some(total)
}

struct Timeline {
    start_number: u64,
    ticks: Vec<u64>,
}

fn segment_times(tmpl: &Node, period: &Node, mpd: &Node) -> Result<Timeline> {
    let start_number = tmpl
        .attr("startNumber")
        .and_then(|s| s.parse().ok())
        .unwrap_or(1);
    let d_default = tmpl
        .attr("duration")
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    if let Some(timeline) = tmpl.child("SegmentTimeline") {
        let points: Vec<(Option<u64>, u64, i64)> = timeline
            .children
            .iter()
            .filter(|c| c.name == "S")
            .filter_map(|s| {
                let d = s.attr("d")?.parse::<u64>().ok()?;
                let t = s.attr("t").and_then(|v| v.parse::<u64>().ok());
                let r = s.attr("r").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
                (d > 0).then_some((t, d, r))
            })
            .collect();
        if !points.is_empty() {
            let timescale = tmpl
                .attr("timescale")
                .and_then(|ts| ts.parse::<f64>().ok())
                .unwrap_or(1000.0);
            let duration_ticks = period
                .attr("duration")
                .or_else(|| mpd.attr("mediaPresentationDuration"))
                .and_then(iso8601_seconds)
                .map(|secs| (secs * timescale).round() as u64);
            let mut times = Vec::new();
            let mut next_t = 0u64;
            for (index, (t, d, r)) in points.iter().enumerate() {
                let start = t.unwrap_or(next_t);
                let count = if *r >= 0 {
                    (*r as u64).saturating_add(1)
                } else {
                    let end = points
                        .get(index + 1)
                        .and_then(|p| p.0)
                        .or(duration_ticks)
                        .unwrap_or(start + d);
                    end.saturating_sub(start).div_ceil(*d).max(1)
                };
                for k in 0..count {
                    if times.len() >= MAX_SEGMENTS {
                        return Err(Error::Data("DASH manifest has too many segments".into()));
                    }
                    times.push(start + k * *d);
                }
                next_t = start + count * *d;
            }
            return Ok(Timeline {
                start_number,
                ticks: times,
            });
        }
    }
    if d_default > 0 {
        if let Some(secs) = period
            .attr("duration")
            .or_else(|| mpd.attr("mediaPresentationDuration"))
            .and_then(iso8601_seconds)
        {
            let total_ticks = (secs * 1000.0).round() as u64;
            let count = total_ticks.div_ceil(d_default).max(1);
            if count as usize <= MAX_SEGMENTS {
                return Ok(Timeline {
                    start_number,
                    ticks: (0..count).map(|i| i * d_default).collect(),
                });
            }
        }
    }
    Ok(Timeline {
        start_number,
        ticks: Vec::new(),
    })
}

/// Parses a Tidal DASH MPD into absolute init/media URLs, preferring FLAC when requested.
pub(super) fn parse_dash(xml: &str, prefer_flac: bool) -> Result<DashPlan> {
    let root = xml_tree(xml)?;
    let mpd = root
        .child("MPD")
        .or_else(|| {
            if root.name == "MPD" {
                Some(&root)
            } else {
                None
            }
        })
        .ok_or_else(|| Error::Data("DASH manifest has no MPD root".into()))?;
    let mut candidates = Vec::new();
    for period in mpd.children.iter().filter(|c| c.name == "Period") {
        for adaptation in period.children.iter().filter(|c| c.name == "AdaptationSet") {
            for rep in adaptation
                .children
                .iter()
                .filter(|c| c.name == "Representation")
            {
                candidates.push(Candidate {
                    rep,
                    adaptation,
                    period,
                    mpd,
                });
            }
        }
        for rep in period
            .children
            .iter()
            .filter(|c| c.name == "Representation")
        {
            candidates.push(Candidate {
                rep,
                adaptation: period,
                period,
                mpd,
            });
        }
    }
    if candidates.is_empty() {
        return Err(Error::Data("DASH manifest has no Representations".into()));
    }
    let audio_only = || {
        candidates
            .iter()
            .filter(|c| c.is_audio())
            .collect::<Vec<_>>()
    };
    let mut pool = audio_only();
    if pool.is_empty() {
        pool = candidates.iter().collect();
    }
    if prefer_flac {
        let flac: Vec<_> = pool
            .iter()
            .copied()
            .filter(|c| {
                c.codecs_lower().contains("flac")
                    || c.rep
                        .attr("mimeType")
                        .is_some_and(|m| m.to_ascii_lowercase().contains("flac"))
            })
            .collect();
        if !flac.is_empty() {
            pool = flac;
        }
    }
    let chosen = pool
        .into_iter()
        .max_by_key(|c| {
            c.rep
                .attr("bandwidth")
                .and_then(|b| b.parse::<u64>().ok())
                .unwrap_or(0)
        })
        .ok_or_else(|| Error::Data("DASH manifest has no usable Representation".into()))?;

    let flac = chosen.codecs_lower().contains("flac");
    let rep_id = chosen.rep.attr("id").unwrap_or("audio");
    let base = chosen.base_url();

    if let Some(list) = chosen.child("SegmentList") {
        let init_url = list
            .child("Initialization")
            .and_then(|n| n.attr("sourceURL"))
            .map(|template| expand_template(template, rep_id, 1, 0))
            .transpose()?
            .map(|u| resolve_url(base.as_deref(), &u));
        let segment_urls = list
            .children
            .iter()
            .filter(|n| n.name == "SegmentURL")
            .filter_map(|n| n.attr("media"))
            .map(|template| {
                expand_template(template, rep_id, 1, 0).map(|u| resolve_url(base.as_deref(), &u))
            })
            .collect::<Result<Vec<_>>>()?;
        if segment_urls.is_empty() {
            return Err(Error::Data("DASH SegmentList has no SegmentURLs".into()));
        }
        return Ok(DashPlan {
            init_url,
            segment_urls,
            flac,
        });
    }

    let tmpl = chosen
        .child("SegmentTemplate")
        .ok_or_else(|| Error::Data("DASH Representation has no SegmentTemplate".into()))?;
    let media = tmpl
        .attr("media")
        .ok_or_else(|| Error::Data("DASH SegmentTemplate has no media template".into()))?;
    let timeline = segment_times(tmpl, chosen.period, mpd)?;
    if timeline.ticks.is_empty() && (media.contains("$Number") || media.contains("$Time")) {
        return Err(Error::Data(
            "DASH manifest is missing segment timeline".into(),
        ));
    }
    let init_url = tmpl
        .attr("initialization")
        .map(|template| expand_template(template, rep_id, timeline.start_number, 0))
        .transpose()?
        .map(|u| resolve_url(base.as_deref(), &u));
    let segment_urls = if timeline.ticks.is_empty() {
        vec![resolve_url(
            base.as_deref(),
            &expand_template(media, rep_id, timeline.start_number, 0)?,
        )]
    } else {
        let mut urls = Vec::with_capacity(timeline.ticks.len());
        for (index, time) in timeline.ticks.iter().enumerate() {
            let number = timeline.start_number + index as u64;
            urls.push(resolve_url(
                base.as_deref(),
                &expand_template(media, rep_id, number, *time)?,
            ));
        }
        urls
    };
    Ok(DashPlan {
        init_url,
        segment_urls,
        flac,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_number_time_representation_id_and_dollar_literals() {
        let s = expand_template(
            "https://cdn.test/$RepresentationID$/$Number%05d$/$Time$/$Number$/$$x.m4a",
            "FLAC_44100",
            7,
            96000,
        )
        .unwrap();
        assert_eq!(s, "https://cdn.test/FLAC_44100/00007/96000/7/$x.m4a");
        assert!(expand_template("$Bogus$", "r", 1, 0).is_err());
        assert!(expand_template("unclosed$", "r", 1, 0).is_err());
    }

    #[test]
    fn chooses_bandwidth_and_expands_timeline_with_offsets_and_repeats() {
        let mpd = r#"<?xml version="1.0"?>
<MPD xmlns="urn:mpeg:dash:schema:mpd:2011" mediaPresentationDuration="PT1M">
  <Period>
    <AdaptationSet contentType="audio">
      <Representation id="low" bandwidth="128000" codecs="mp4a.40.2">
        <SegmentTemplate initialization="https://cdn.tidal.test/init-$RepresentationID$.mp4" media="seg-$Number$.m4s" startNumber="5">
          <SegmentTimeline><S t="0" d="96000" r="1"/></SegmentTimeline>
        </SegmentTemplate>
      </Representation>
      <Representation id="hi" bandwidth="96000" codecs="flac">
        <mpd:SegmentTemplate xmlns:mpd="urn:mpeg:dash:schema:mpd:2011" initialization="https://cdn.tidal.test/init-$RepresentationID$.mp4" media="https://cdn.tidal.test/s-$Time$.m4s" startNumber="3">
          <SegmentTimeline>
            <S t="1000" d="96000" r="2"/>
            <S d="96000" r="1"/>
          </SegmentTimeline>
        </mpd:SegmentTemplate>
      </Representation>
    </AdaptationSet>
  </Period>
</MPD>"#;
        let plan = parse_dash(mpd, true).unwrap();
        assert!(plan.flac);
        assert_eq!(
            plan.init_url.as_deref(),
            Some("https://cdn.tidal.test/init-hi.mp4")
        );
        assert_eq!(
            plan.segment_urls,
            vec![
                "https://cdn.tidal.test/s-1000.m4s",
                "https://cdn.tidal.test/s-97000.m4s",
                "https://cdn.tidal.test/s-193000.m4s",
                "https://cdn.tidal.test/s-289000.m4s",
                "https://cdn.tidal.test/s-385000.m4s",
            ]
        );
        let lossy = parse_dash(mpd, false).unwrap();
        assert!(!lossy.flac);
        assert_eq!(
            lossy.init_url.as_deref(),
            Some("https://cdn.tidal.test/init-low.mp4")
        );
    }

    #[test]
    fn handles_negative_repeat_base_urls_and_segment_lists() {
        let mpd = r#"<MPD mediaPresentationDuration="PT10S"><Period duration="PT10S"><AdaptationSet>
          <Representation id="r1" bandwidth="100000" codecs="mp4a.40.2">
            <BaseURL>https://cdn.example.com/dir/</BaseURL>
            <SegmentTemplate media="chunk-$Number$-$Time$.m4s" initialization="init.mp4">
              <SegmentTimeline><S t="0" d="2000" r="-1"/><S t="8000" d="2000" r="0"/></SegmentTimeline>
            </SegmentTemplate>
          </Representation>
        </AdaptationSet></Period></MPD>"#;
        let plan = parse_dash(mpd, false).unwrap();
        assert_eq!(
            plan.init_url.as_deref(),
            Some("https://cdn.example.com/dir/init.mp4")
        );
        assert_eq!(
            plan.segment_urls,
            vec![
                "https://cdn.example.com/dir/chunk-1-0.m4s",
                "https://cdn.example.com/dir/chunk-2-2000.m4s",
                "https://cdn.example.com/dir/chunk-3-4000.m4s",
                "https://cdn.example.com/dir/chunk-4-6000.m4s",
                "https://cdn.example.com/dir/chunk-5-8000.m4s",
            ]
        );

        let list_mpd = r#"<MPD><Period><AdaptationSet><Representation id="v" bandwidth="5" codecs="flac">
          <SegmentList><Initialization sourceURL="https://x.test/i.m4a"/><SegmentURL media="https://x.test/a.m4s"/><SegmentURL media="https://x.test/b.m4s"/></SegmentList>
        </Representation></AdaptationSet></Period></MPD>"#;
        let list_plan = parse_dash(list_mpd, true).unwrap();
        assert_eq!(
            list_plan.all_urls(),
            vec![
                "https://x.test/i.m4a",
                "https://x.test/a.m4s",
                "https://x.test/b.m4s"
            ]
        );
        assert!(parse_dash("<not-xml", false).is_err());
    }
}
