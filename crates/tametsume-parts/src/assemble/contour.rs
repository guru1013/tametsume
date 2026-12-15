//! The outline of the gap between the thighs, seen from the front: whether it is one clean
//! arch or V, or has a step or a kink in it. The body is drawn flat into a grid, the gap found as
//! the empty run between the legs, and its edge followed up to the crotch and down the thighs.

use glam::{Vec2, Vec3};

const CELL: f32 = 0.004;
const X0: f32 = -1.2;
const WIDTH: usize = 600;
const HEIGHT: usize = 480;
/// The gap is followed this far below its top.
const DOWN: f32 = 0.12;
/// A turn of the outline over this length either side of a point counts at this many degrees.
const REACH: f32 = 0.02;
pub const CORNER_DEGREES: f32 = 70.0;
/// Legs closer than this at the thigh leave no gap to judge, metres.
const MIN_GAP: f32 = 0.05;
/// In a deep lunge the outline runs along a level thigh's underside and turns down the shin at
/// the knee. A turn lower than the knee nearest it and more than this below the crotch is that
/// knee's, metres; the crotch's own corners sit at its top.
const UNDER_CROTCH: f32 = 0.04;

pub struct Contour {
    /// Corners sharper than `CORNER_DEGREES`: a V or an arch has one at most, the top.
    pub corners: usize,
    /// The sharpest turn, degrees, and where (x, y).
    pub turn: f32,
    pub at: Vec2,
    pub apex: f32,
    pub width: f32,
    pub points: Vec<Vec2>,
}

fn mask(positions: &[Vec3], indices: &[u32]) -> Vec<bool> {
    let mut m = vec![false; WIDTH * HEIGHT];
    for t in indices.chunks(3) {
        let p: Vec<Vec2> = t.iter().map(|&i| Vec2::new(positions[i as usize].x, positions[i as usize].y)).collect();
        let (low, high) = (p[0].min(p[1]).min(p[2]), p[0].max(p[1]).max(p[2]));
        let col = |x: f32| (((x - X0) / CELL).floor() as i64).clamp(0, WIDTH as i64 - 1) as usize;
        let row = |y: f32| ((y / CELL).floor() as i64).clamp(0, HEIGHT as i64 - 1) as usize;
        let area = (p[1] - p[0]).perp_dot(p[2] - p[0]);
        if area.abs() < 1e-12 {
            continue;
        }
        for r in row(low.y)..=row(high.y) {
            for c in col(low.x)..=col(high.x) {
                let q = Vec2::new(X0 + (c as f32 + 0.5) * CELL, (r as f32 + 0.5) * CELL);
                let a = (p[1] - q).perp_dot(p[2] - q) / area;
                let b = (p[2] - q).perp_dot(p[0] - q) / area;
                if a >= -0.05 && b >= -0.05 && 1.0 - a - b >= -0.05 {
                    m[r * WIDTH + c] = true;
                }
            }
        }
    }
    m
}

/// The empty runs of a row that are shut in on both sides, as (first, last) columns.
fn gaps(m: &[bool], r: usize) -> Vec<(usize, usize)> {
    let row = &m[r * WIDTH..(r + 1) * WIDTH];
    let (Some(first), Some(last)) = (row.iter().position(|&f| f), row.iter().rposition(|&f| f)) else { return Vec::new() };
    let mut out = Vec::new();
    let mut c = first;
    while c <= last {
        if row[c] {
            c += 1;
            continue;
        }
        let start = c;
        while !row[c] {
            c += 1;
        }
        out.push((start, c - 1));
    }
    out
}

fn follow(m: &[bool], mut r: usize, mut run: (usize, usize), up: bool, stop: usize, out: &mut Vec<(usize, (usize, usize))>) {
    loop {
        out.push((r, run));
        let next = if up { r + 1 } else { r.wrapping_sub(1) };
        if next >= HEIGHT || (!up && next < stop) || (up && next > stop) {
            return;
        }
        let best = gaps(m, next).into_iter().filter(|g| g.0 <= run.1 && g.1 >= run.0).max_by_key(|g| g.1.min(run.1) - g.0.max(run.0));
        match best {
            Some(g) => (r, run) = (next, g),
            None => return,
        }
    }
}

/// The gap between the thighs of the posed body, `crotch` being the height of the crotch and
/// `knees` the knee joints seen from the front (x, y).
pub fn inner_thigh(positions: &[Vec3], indices: &[u32], crotch: f32, knees: [Vec2; 2]) -> Option<Contour> {
    let m = mask(positions, indices);
    let start = ((crotch - 0.10) / CELL) as usize;
    let widest = gaps(&m, start).into_iter().max_by_key(|g| g.1 - g.0)?;
    if ((widest.1 - widest.0 + 1) as f32) * CELL < MIN_GAP {
        return None;
    }
    let mut rows = Vec::new();
    follow(&m, start, widest, true, HEIGHT - 1, &mut rows);
    let apex_row = rows.last()?.0;
    let mut below = Vec::new();
    follow(&m, start, widest, false, apex_row.saturating_sub((DOWN / CELL) as usize), &mut below);
    // Rows from the bottom up to the apex.
    let mut all: Vec<(usize, (usize, usize))> = below.into_iter().rev().chain(rows.into_iter().skip(1)).collect();
    all.sort_by_key(|r| r.0);
    all.dedup_by_key(|r| r.0);
    if all.len() < 8 {
        return None;
    }
    let smooth = |v: Vec<f32>| -> Vec<f32> { (0..v.len()).map(|i| v[i.saturating_sub(1)..=(i + 1).min(v.len() - 1)].iter().sum::<f32>() / v[i.saturating_sub(1)..=(i + 1).min(v.len() - 1)].len() as f32).collect() };
    let left = smooth(all.iter().map(|r| X0 + (r.1.0 as f32) * CELL).collect());
    let right = smooth(all.iter().map(|r| X0 + (r.1.1 as f32 + 1.0) * CELL).collect());
    let y = |i: usize| (all[i].0 as f32 + 0.5) * CELL;
    let mut line: Vec<Vec2> = (0..all.len()).map(|i| Vec2::new(left[i], y(i))).collect();
    line.extend((0..all.len()).rev().map(|i| Vec2::new(right[i], y(i))));
    // Evenly spaced along its length.
    let mut even = vec![line[0]];
    let mut carried = 0.0;
    for w in line.windows(2) {
        let (a, b) = (w[0], w[1]);
        let length = a.distance(b);
        let mut at = 0.01 - carried;
        while at <= length {
            even.push(a + (b - a) * (at / length.max(1e-9)));
            at += 0.01;
        }
        carried = length - (at - 0.01);
    }
    let k = (REACH / 0.01) as usize;
    let mut turns = vec![0.0f32; even.len()];
    for i in k..even.len().saturating_sub(k) {
        let (a, b) = (even[i] - even[i - k], even[i + k] - even[i]);
        turns[i] = a.angle_to(b).to_degrees().abs();
    }
    let at_knee = |p: Vec2| {
        let knee = if knees[0].distance(p) < knees[1].distance(p) { knees[0] } else { knees[1] };
        p.y < knee.y && p.y < crotch - UNDER_CROTCH
    };
    let mut corners = 0;
    let (mut turn, mut at) = (0.0f32, Vec2::ZERO);
    let mut last: Option<usize> = None;
    for i in 1..turns.len().saturating_sub(1) {
        if turns[i] > turn {
            (turn, at) = (turns[i], even[i]);
        }
        if turns[i] > CORNER_DEGREES && turns[i] >= turns[i - 1] && turns[i] >= turns[i + 1] && last.is_none_or(|l| i - l > 2 * k) && !at_knee(even[i]) {
            corners += 1;
            last = Some(i);
        }
    }
    let width = (right[all.len() - 1] - left[all.len() - 1]).abs().max((right[0] - left[0]).abs());
    Some(Contour { corners, turn, at, apex: y(all.len() - 1), width, points: even })
}
