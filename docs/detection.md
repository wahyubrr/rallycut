# How RallyCut selects tennis clips

RallyCut offers three detection modes. Select one under **Detection and quality**
or use the CLI flags below. Detection runs locally and requires usable audio.
For a silent recording, Smart Crop can process the full recording with
`--crop-only` and `--smart-crop portrait` or `--smart-crop landscape`.

| Mode | CLI selection | What qualifies |
| --- | --- | --- |
| Standard | No mode flag | A group of likely hits with court movement and at least one strong impact. Can include an isolated serve. |
| Fast | `--fast` | Standard's grouping rules using audio alone. Useful for a first pass on clean audio. |
| Highlight | `--highlight` | A minimum number of estimated hits, with motion verification and two separate stroke-like movements by default. |

## Reproduce the tighter Highlight edit

For a match with too much time between points, start with these settings.
They also work for practice exchanges. There is no requirement for a serve,
a point winner, or a particular number of players.

| App setting | Default | Tighter edit | CLI for the tighter edit |
| --- | --- | --- | --- |
| Minimum hits per rally | 3 | 3 | `--min-hits 3` |
| Maximum hit gap | 4 s | 2.5 s | `--hit-gap 2.5` |
| Before first hit | 2.5 s | 1 s | `--lead-in 1` |
| After last hit | 2.5 s | 1 s | `--follow-through 1` |
| Detection threshold | 9 | 9 | `--threshold 9` |
| Allow missed hits | On | On | Leave enabled |
| Verify player movement | On | On | Leave enabled |
| Require two stroke-like movements | On | On | Leave enabled |

Choose **Combined** and leave **Precise cuts** and **Smart Crop** off to
copy the source streams. The following command uses the same settings.

```sh
./bin/rallycut -i match.mov -o highlights --highlight \
  --min-hits 3 --hit-gap 2.5 --lead-in 1 --follow-through 1 --threshold 9
```

For a folder, replace `match.mov` with the folder path. Add `--split` for
separate clips or `--timestamp-only` to inspect proposed boundaries first.
Use a fresh output directory for each video comparison.

## What the detector measures

1. **Find likely contacts.** The audio analyzer converts the first audio
   stream to mono at 48 kHz. Every 20 ms, it measures five frequency bands
   and compares their levels with recent sound and the local background.
   A sharp rise produces an impact score. Stronger peaks suppress weaker
   peaks within 400 ms. A score is a relative measure, not a probability.
2. **Check court movement.** Standard and default Highlight decode a
   320 × 180 view at 10 frames per second. Around each candidate, the
   detector checks five samples spaced 200 ms apart. It looks for sustained
   changes in the same small region, rejects flashes and widespread changes,
   and adds 1 or 3 points for supporting motion. A motion check can rescue
   quieter impacts. Candidates without motion evidence are dropped.
3. **Apply the threshold.** The default is 9. The remaining steps depend
   on the selected mode. A nearby court, a footstep or a bounce can still
   generate a plausible contact.

### Standard and Fast

The first gap limit is 3.6 seconds. After two intervals, the limit follows
2.3 times the median of the last five available intervals, bounded between
2.5 and 4.5 seconds. A group needs one score at least 2 above the threshold.
A lone impact needs 4 above it. RallyCut adds 1.7 seconds before and 1.6
seconds after each accepted group and merges overlapping ranges.

Fast skips video analysis for detection. Smart Crop still analyzes frames
during export if enabled.

### Highlight

1. **Filter repeated handling before counting hits.** The stroke check
   uses the existing motion frames. It looks for three consecutive soft
   impacts at similar intervals near the same moving region. The maximum
   interval is 1.4 seconds and the longer interval can be at most 1.6 times
   the shorter one. All three scores must be below 16 after motion bonuses.
   The dominant regions must stay within 1.25 times their largest height
   horizontally and 0.6 times that height vertically. Overlapping triplets
   can form a longer run.
2. **Protect play.** Clear swing motion, sustained movement at a different
   court depth, or missing visual evidence prevents that triplet from being
   rejected. The detector also keeps a quiet run when an impact scoring at
   least 16 occurs within two seconds on each side. This protects exchanges
   where the far player's shots are difficult to hear. The check estimates
   handling from rhythm and motion. It cannot identify every hand bounce
   or distinguish every tap from a quiet volley.
3. **Group the remaining hits.** The maximum hit gap accepts 2–8 seconds.
   With **Allow missed hits** enabled, a gap up to 1.6 times that limit can
   stay in the exchange if the intervals immediately before and after it
   each fit the normal limit and are within 30% of half the longer gap.
   With a 2.5-second setting this can bridge up to 4 seconds. A missed hit
   never increases the count. Use `--strict-gap` to disable this exception.
4. **Qualify the exchange.** The minimum accepts 3–30 estimated hits.
   The default stroke check also requires two distinct bursts of movement
   associated with different hits. Each burst must fall within 0.3 seconds
   of a hit and be at least 0.7 seconds from the other burst. The detector
   compares motion intensity and width against nearby frames. It can trim
   extended sequences of unsupported sounds at the edges while preserving
   the minimum count. A qualifying exchange starts at its first retained
   hit, even when the minimum is reached later.
5. **Add context.** Padding accepts 0–10 seconds on each end and stays
   inside the recording. Overlapping padding is shared between neighbors.
   A bounce can still be visible during preparation even when it contributed
   nothing to the hit count.

Use `--basic-motion` to keep court motion verification while disabling the
two-burst requirement, bounce filter and edge trimming. Use `--audio-only`
to skip all motion checks while keeping Highlight's grouping and minimum.
These switches apply only to Highlight.

## Check the result

The `active-points.md` report uses **source time**. The combined video has
its own timeline because RallyCut removes gaps. Highlight reports include
the settings, duration, estimated count and retained contact times for
each clip. Counts are approximate and can include multiple nearby exchanges.

Stream copy preserves encoded video and audio. The cut starts at an earlier
keyframe when needed and extends through the final group of pictures.
Overlapping or touching cuts can become one clip. Timestamp-only reports
show the proposed cuts before this alignment. Precise cuts and Smart Crop
re-encode and can change quality. Crop tracking and Ball Trail affect
framing and presentation only.

### Example from one match recording

The same input was processed with the tighter settings above before and
after enabling the repeated bounce filter. Both runs used stream copy.

| Measurement | Before | After |
| --- | ---: | ---: |
| Combined duration | 05:10.36 | 04:14.88 |
| Estimated contacts in the report | 237 | 186 |
| Exported clips | 26 | 26 |

The earlier edit joined two points across a break. The new report ends
one clip at 02:45.30 and starts the next at 02:49.67 in the source.
Contacts at 02:45.16, 02:46.28 and 02:47.14 no longer count. The first
is still inside the padded cut. The exchange around 03:34.80–03:39.14
remains continuous. This comparison covers one recording and measures
selection changes, not accuracy across matches.

## Tuning

| Symptom | First adjustment |
| --- | --- |
| Too much time before or after play | Shorten padding. Check keyframe expansion if the video still has extra footage. |
| Separate points joined together | Lower the maximum hit gap, then try disabling missed-hit tolerance. |
| A rally ends during a quiet return | Increase the gap, enable missed-hit tolerance and check whether the return appears in the report. |
| Too few highlights | Keep the minimum at 3. Lower the threshold a little or try basic motion for distant players. |
| Nearby courts trigger clips | Restrict the court rectangle to the players on your court. Try `--court 10,40,80,50` for a region starting 10% from the left and 40% from the top, spanning 80% width and 50% height. |
| Aces or short drills are missing | Use Standard to allow isolated strong impacts. |

For implementation and tests, see `rallycut-core/src/{lib,motion,highlight,strokes}.rs`
under `crates/`. The FFmpeg adapter handles decoding, keyframe alignment
and export. Run `cargo test --locked --workspace` from the project root.
