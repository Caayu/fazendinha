//! Layered ("paper doll") humanoid sprite: the farmer and every villager.
//!
//! A pose is a small 3D skeleton in the character's own frame (x = character's right, y = up,
//! z = forward, in sprite pixels, origin on the ground between the feet). Each facing direction
//! projects the same skeleton, so one animation drives all four views. Arms and legs are solved
//! with two-bone IK; tools are 3D handles and heads projected the same way, so a swing is a real
//! rotation of the arms and the tool, not a swapped picture.
//!
//! Layers (drawn back to front by their depth towards the camera):
//! far arm / tool behind the body → legs → torso → head and hair → hat → tool in front → near arm.
//! Each layer gets its own selective outline, so the near arm reads over the torso and the hands
//! over the handle.

use bevy::math::{Vec2, Vec3};

use super::canvas::{mix, noise, rgb, scale, Layer, Px, Ramp};

/// Cell width in pixels.
pub const CELL_W: i32 = 64;
/// Cell height: 64 rows stand upright above the feet, the last 14 rows ("apron") are laid flat
/// on the ground in front of the character so a tool can strike the tile ahead in the front view.
pub const CELL_H: i32 = 78;
/// Sprite row of the ground line (y grows downwards).
pub const FEET_Y: f32 = 63.0;
pub const CX: f32 = 32.0;

const HIP_U: f32 = 13.5;
const SHOULDER_U: f32 = 24.5;
const HEAD_U: f32 = 32.5;
const THIGH: f32 = 6.6;
const SHIN: f32 = 6.4;
const UPPER_ARM: f32 = 5.6;
const FOREARM: f32 = 5.4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HairStyle {
    /// Short tousled hair (the farmer).
    Tousled,
    /// Chin-length bob with straight bangs.
    Bob,
    /// High ponytail.
    Ponytail,
    /// Long hair down the back.
    Long,
    /// Short neat side part.
    Neat,
    /// Thin hair on the sides, bald crown (elders).
    Balding,
    /// Low tail at the nape (traveller).
    LowTail,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hat {
    None,
    Straw,
    Cap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bottom {
    Overalls,
    Pants,
    Skirt,
    Dress,
}

#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub skin: u32,
    pub hair: u32,
    pub eyes: u32,
    pub hair_style: HairStyle,
    pub hat: Hat,
    pub hat_color: u32,
    pub hat_band: u32,
    pub shirt: u32,
    pub rolled_sleeves: bool,
    pub bottom: Bottom,
    pub bottom_color: u32,
    pub apron: Option<u32>,
    pub boots: u32,
    pub scarf: Option<u32>,
    pub beard: Option<u32>,
    pub lashes: bool,
    /// Shoulder width multiplier (1.0 = farmer).
    pub build: f32,
    /// Extra height in pixels (taller adults, shorter teens).
    pub height: f32,
    pub glasses: bool,
    pub bag_strap: Option<u32>,
}

impl Look {
    /// The farmer of Vale Verde: straw hat with a red band, chestnut hair, cream shirt with rolled
    /// sleeves, denim overalls with brass buttons, a mustard neckerchief and leather boots.
    pub fn farmer() -> Self {
        Self {
            skin: 0xF6C9A4,
            hair: 0x6B3F24,
            eyes: 0x2E2438,
            hair_style: HairStyle::Tousled,
            hat: Hat::Straw,
            hat_color: 0xE9C46A,
            hat_band: 0xC8423A,
            shirt: 0xF1E4CC,
            rolled_sleeves: true,
            bottom: Bottom::Overalls,
            bottom_color: 0x3F6FB5,
            apron: None,
            boots: 0x7A4A2A,
            scarf: Some(0xE9A93A),
            beard: None,
            lashes: false,
            build: 1.0,
            height: 0.0,
            glasses: false,
            bag_strap: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Eyes {
    Open,
    Closed,
    /// Concentration (half-closed, brows down).
    Focus,
    /// Surprise or effort peak.
    Wide,
    /// Happy upturned arcs.
    Happy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mouth {
    Smile,
    Neutral,
    Open,
    /// Teeth-gritted effort.
    Effort,
    Chew,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToolKind {
    Hoe,
    Axe,
    Pickaxe,
    Scythe,
    Can,
    Rod,
    Pouch,
    Shears,
    Bucket,
}

#[derive(Clone, Copy, Debug)]
pub struct ToolPose {
    pub kind: ToolKind,
    /// Where the right hand grips the handle (local frame).
    pub grip: Vec3,
    /// Unit vector from the grip towards the tool head.
    pub axis: Vec3,
    /// Unit vector of the blade / spout (perpendicular to the axis).
    pub edge: Vec3,
    /// Axis a moment ago: draws a motion smear between the two (fast swings only).
    pub smear_from: Option<Vec3>,
    /// Metal tier colour (hoe, axe, pickaxe, scythe, can).
    pub tier: u8,
    /// Watering can: water is pouring.
    pub pouring: bool,
    /// Fishing rod: tip bend (0 straight, 1 strong pull).
    pub bend: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub dir: u8,
    /// Whole body up/down (pixels, + up).
    pub bob: f32,
    /// 0..1 knee bend (hips go down, knees forward).
    pub crouch: f32,
    /// Shoulders forward (+) or back (-), pixels.
    pub lean: f32,
    /// Squash (+) / stretch (-) of the torso and head, about ±1.
    pub squash: f32,
    /// Head offset from the neck (x lateral, y up, z forward).
    pub head: Vec3,
    pub hand_r: Vec3,
    pub hand_l: Vec3,
    pub foot_r: Vec3,
    pub foot_l: Vec3,
    pub tool: Option<ToolPose>,
    pub eyes: Eyes,
    pub mouth: Mouth,
    /// Hair and hat follow-through (pixels, + lags downwards).
    pub hair_lag: f32,
    /// Skirt / ponytail swing (-1..1).
    pub sway: f32,
}

impl Pose {
    pub fn rest(dir: u8) -> Self {
        Self {
            dir,
            bob: 0.0,
            crouch: 0.0,
            lean: 0.0,
            squash: 0.0,
            head: Vec3::ZERO,
            hand_r: Vec3::new(6.6, 14.2, 0.8),
            hand_l: Vec3::new(-6.6, 14.2, 0.8),
            foot_r: Vec3::new(2.6, 0.0, 0.0),
            foot_l: Vec3::new(-2.6, 0.0, 0.0),
            tool: None,
            eyes: Eyes::Open,
            mouth: Mouth::Smile,
            hair_lag: 0.0,
            sway: 0.0,
        }
    }
}

/// Screen projection of the character frame for one facing direction.
#[derive(Clone, Copy)]
struct View {
    dir: u8,
    cx: f32,
}

impl View {
    fn p(&self, v: Vec3) -> Vec2 {
        match self.dir {
            0 => Vec2::new(self.cx - v.x, FEET_Y - v.y + v.z * 0.5),
            1 => Vec2::new(self.cx + v.x, FEET_Y - v.y - v.z * 0.5),
            3 => Vec2::new(self.cx + v.z, FEET_Y - v.y + v.x * 0.22),
            _ => Vec2::new(self.cx - v.z, FEET_Y - v.y - v.x * 0.22),
        }
    }

    /// Distance towards the camera (positive = in front of the body).
    fn depth(&self, v: Vec3) -> f32 {
        match self.dir {
            0 => v.z,
            1 => -v.z,
            3 => v.x,
            _ => -v.x,
        }
    }

    fn side(&self) -> bool {
        self.dir >= 2
    }

    /// +1 when the character looks towards screen right.
    fn facing(&self) -> f32 {
        if self.dir == 2 {
            -1.0
        } else {
            1.0
        }
    }
}

/// Projects a point of the character frame into sprite pixels for facing `dir`.
pub fn project(dir: u8, v: Vec3) -> Vec2 {
    View { dir: dir & 3, cx: CX }.p(v)
}

/// Two-bone IK: the joint between `root` and `target` for bone lengths `l1`, `l2`, bending
/// towards `pole`.
fn ik(root: Vec3, target: Vec3, l1: f32, l2: f32, pole: Vec3) -> (Vec3, Vec3) {
    let to = target - root;
    let mut d = to.length();
    let reach = (l1 + l2) * 0.995;
    let dir = if d > 1e-4 { to / d } else { Vec3::NEG_Y };
    let end = if d > reach {
        d = reach;
        root + dir * reach
    } else {
        target
    };
    let cos_a = ((l1 * l1 + d * d - l2 * l2) / (2.0 * l1 * d.max(1e-3))).clamp(-1.0, 1.0);
    let sin_a = (1.0 - cos_a * cos_a).sqrt();
    let mut perp = pole - dir * pole.dot(dir);
    if perp.length_squared() < 1e-5 {
        perp = Vec3::Z - dir * dir.z;
    }
    let perp = perp.normalize_or_zero();
    (root + dir * (l1 * cos_a) + perp * (l1 * sin_a), end)
}

struct Palette {
    skin: Ramp,
    hair: Ramp,
    shirt: Ramp,
    bottom: Ramp,
    boots: Ramp,
    hat: Ramp,
    band: Ramp,
    scarf: Option<Ramp>,
    apron: Option<Ramp>,
    beard: Option<Ramp>,
    eyes: Px,
}

impl Palette {
    fn of(look: &Look) -> Self {
        Self {
            skin: Ramp::new(look.skin),
            hair: Ramp::new(look.hair),
            shirt: Ramp::new(look.shirt),
            bottom: Ramp::new(look.bottom_color),
            boots: Ramp::new(look.boots),
            hat: Ramp::new(look.hat_color),
            band: Ramp::new(look.hat_band),
            scarf: look.scarf.map(Ramp::new),
            apron: look.apron.map(Ramp::new),
            beard: look.beard.map(Ramp::new),
            eyes: rgb(look.eyes),
        }
    }
}

/// Resolved skeleton for one frame (local frame, pixels).
struct Skeleton {
    hip: Vec3,
    hip_r: Vec3,
    hip_l: Vec3,
    chest: Vec3,
    sh_r: Vec3,
    sh_l: Vec3,
    neck: Vec3,
    head: Vec3,
    knee_r: Vec3,
    knee_l: Vec3,
    foot_r: Vec3,
    foot_l: Vec3,
    elbow_r: Vec3,
    elbow_l: Vec3,
    hand_r: Vec3,
    hand_l: Vec3,
}

fn solve(pose: &Pose, look: &Look) -> Skeleton {
    let crouch = pose.crouch.clamp(0.0, 1.0);
    let squash = pose.squash.clamp(-1.0, 1.0);
    let hip = Vec3::new(0.0, HIP_U + look.height * 0.45 - crouch * 4.6 + pose.bob - squash * 0.5, pose.lean * 0.15 + crouch * 0.6);
    let torso_len = SHOULDER_U - HIP_U + look.height * 0.35 - squash * 0.9;
    let chest = hip + Vec3::new(0.0, torso_len, pose.lean);
    let sw = 6.0 * look.build;
    let sh_r = chest + Vec3::new(sw, -0.6, 0.0);
    let sh_l = chest + Vec3::new(-sw, -0.6, 0.0);
    let neck = chest + Vec3::new(0.0, 1.6, pose.lean * 0.1);
    let head = chest + Vec3::new(0.0, HEAD_U - SHOULDER_U + look.height * 0.2 - squash * 0.6, pose.lean * 0.25) + pose.head;
    let hip_r = hip + Vec3::new(3.0, 0.0, 0.0);
    let hip_l = hip + Vec3::new(-3.0, 0.0, 0.0);
    let knee_pole = Vec3::new(0.0, 0.0, 1.0);
    let leg_scale = (HIP_U + look.height * 0.45) / HIP_U;
    let (knee_r, foot_r) = ik(hip_r, pose.foot_r + Vec3::Y * 1.2, THIGH * leg_scale, SHIN * leg_scale, knee_pole + Vec3::X * 0.15);
    let (knee_l, foot_l) = ik(hip_l, pose.foot_l + Vec3::Y * 1.2, THIGH * leg_scale, SHIN * leg_scale, knee_pole - Vec3::X * 0.15);
    // Elbows bend back and out.
    let (elbow_r, hand_r) = ik(sh_r, pose.hand_r, UPPER_ARM, FOREARM, Vec3::new(0.7, -0.3, -1.0));
    let (elbow_l, hand_l) = ik(sh_l, pose.hand_l, UPPER_ARM, FOREARM, Vec3::new(-0.7, -0.3, -1.0));
    Skeleton { hip, hip_r, hip_l, chest, sh_r, sh_l, neck, head, knee_r, knee_l, foot_r: foot_r - Vec3::Y * 1.2, foot_l: foot_l - Vec3::Y * 1.2, elbow_r, elbow_l, hand_r, hand_l }
}

/// Renders one frame (`CELL_W` x `CELL_H` RGBA, feet on row `FEET_Y`).
pub fn render(look: &Look, pose: &Pose) -> Layer {
    let view = View { dir: pose.dir & 3, cx: CX };
    let pal = Palette::of(look);
    let sk = solve(pose, look);
    let mut canvas = Layer::new(CELL_W, CELL_H);

    // Parts in front of / behind the torso.
    let arm_depth = |e: Vec3, h: Vec3| view.depth((e + h) * 0.5);
    let r_depth = arm_depth(sk.elbow_r, sk.hand_r);
    let l_depth = arm_depth(sk.elbow_l, sk.hand_l);
    let tool_depth = pose.tool.map(|t| view.depth(t.grip + t.axis * 9.0));

    let mut back: Vec<(f32, Part)> = Vec::new();
    let mut front: Vec<(f32, Part)> = Vec::new();
    let mut place = |d: f32, p: Part| if d < -1.2 { back.push((d, p)) } else { front.push((d, p)) };
    place(r_depth, Part::ArmR);
    place(l_depth, Part::ArmL);
    if let Some(d) = tool_depth {
        // The hands always close over the handle: the tool goes just behind its holding arm.
        place(d.min(r_depth + 0.01) - 0.02, Part::Tool);
    }
    back.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    front.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());

    for (_, part) in &back {
        draw_part(&mut canvas, *part, look, &pal, pose, &sk, view);
    }
    // Legs: far leg first.
    let (far, near) = if view.depth(sk.hip_r) >= view.depth(sk.hip_l) { (false, true) } else { (true, false) };
    for right in [far, near] {
        let mut l = Layer::new(CELL_W, CELL_H);
        draw_leg(&mut l, look, &pal, &sk, view, right, pose);
        l.sel_outline(pal.boots.outline());
        canvas.over(&l);
    }
    if matches!(look.bottom, Bottom::Skirt | Bottom::Dress) {
        let mut l = Layer::new(CELL_W, CELL_H);
        draw_skirt(&mut l, look, &pal, &sk, view, pose);
        l.sel_outline(pal.bottom.outline());
        canvas.over(&l);
    }
    {
        let mut l = Layer::new(CELL_W, CELL_H);
        draw_torso(&mut l, look, &pal, &sk, view);
        l.sel_outline(pal.shirt.outline());
        canvas.over(&l);
        draw_torso_details(&mut canvas, look, &pal, &sk, view);
    }
    if let (Some(ar), true) = (&pal.apron, view.dir != 1) {
        let mut l = Layer::new(CELL_W, CELL_H);
        draw_apron(&mut l, ar, &sk, view);
        l.sel_outline(ar.outline());
        canvas.over(&l);
    }
    {
        let mut l = Layer::new(CELL_W, CELL_H);
        draw_head(&mut l, look, &pal, &sk, view, pose);
        l.sel_outline(pal.hair.outline());
        canvas.over(&l);
        draw_face(&mut canvas, look, &pal, &sk, view, pose);
    }
    if look.hat != Hat::None {
        let mut l = Layer::new(CELL_W, CELL_H);
        draw_hat(&mut l, look, &pal, &sk, view, pose);
        l.sel_outline(pal.hat.outline());
        // Brim shadow on the face just below the hat.
        shade_under_hat(&mut canvas, &l, &pal);
        canvas.over(&l);
    }
    for (_, part) in &front {
        draw_part(&mut canvas, *part, look, &pal, pose, &sk, view);
    }
    canvas
}

#[derive(Clone, Copy, Debug)]
enum Part {
    ArmR,
    ArmL,
    Tool,
}

fn draw_part(canvas: &mut Layer, part: Part, look: &Look, pal: &Palette, pose: &Pose, sk: &Skeleton, view: View) {
    let mut l = Layer::new(CELL_W, CELL_H);
    match part {
        Part::ArmR | Part::ArmL => {
            let right = matches!(part, Part::ArmR);
            draw_arm(&mut l, look, pal, sk, view, right);
            l.sel_outline(pal.shirt.outline());
        }
        Part::Tool => {
            if let Some(t) = pose.tool {
                if let Some(smear_from) = t.smear_from {
                    draw_smear(canvas, view, &t, smear_from);
                }
                super::tools::draw_tool(&mut l, &t, &|v| view.p(v), &|v| view.depth(v), view.side());
                l.sel_outline(rgb(0x2A1D26));
            }
        }
    }
    canvas.over(&l);
}

fn draw_smear(canvas: &mut Layer, view: View, t: &ToolPose, from: Vec3) {
    let reach = super::tools::head_distance(t.kind);
    for i in 0..14 {
        let k = i as f32 / 13.0;
        let axis = from.lerp(t.axis, k).normalize_or_zero();
        let a = view.p(t.grip + axis * (reach - 2.0));
        let b = view.p(t.grip + axis * (reach + 2.5));
        let alpha = (40.0 + 150.0 * k) as u8;
        let col = [246, 250, 255, alpha];
        canvas.line(a, b, col);
    }
}

fn draw_leg(l: &mut Layer, look: &Look, pal: &Palette, sk: &Skeleton, view: View, right: bool, pose: &Pose) {
    let (hip, knee, foot) = if right { (sk.hip_r, sk.knee_r, sk.foot_r) } else { (sk.hip_l, sk.knee_l, sk.foot_l) };
    let dim = view.depth(hip) < -0.5;
    let pants = if matches!(look.bottom, Bottom::Skirt | Bottom::Dress) { Ramp::from_px(mix(rgb(look.skin), rgb(0xF4F0EA), 0.55)) } else { pal.bottom };
    let pants = if dim { darker(&pants) } else { pants };
    let (h2, k2, f2) = (view.p(hip), view.p(knee), view.p(foot + Vec3::Y * 2.0));
    l.capsule2(h2, k2, 2.6, 2.3, &pants);
    l.capsule2(k2, f2, 2.3, 2.0, &pants);
    // Boot: a rounded block with the toe pointing forward.
    let boots = if dim { darker(&pal.boots) } else { pal.boots };
    let fp = view.p(foot);
    let toe = if view.side() { view.facing() * 1.6 } else { 0.0 };
    let w = if view.side() { 3.6 } else { 2.6 };
    l.cylinder(fp.x - w + toe.min(0.0), fp.y - 3.6, fp.x + w + toe.max(0.0), fp.y + 0.2, 1.4, &boots);
    // Sole and boot-top rim.
    for x in (fp.x - w + toe.min(0.0)).ceil() as i32..(fp.x + w + toe.max(0.0)).floor() as i32 {
        l.paint(x, (fp.y - 0.3).floor() as i32, boots.deep());
    }
    let cuff = (fp.y - 3.8).floor() as i32;
    for x in (fp.x - w + 0.6).ceil() as i32..(fp.x + w - 0.4).floor() as i32 {
        l.paint(x, cuff, boots.light());
    }
    let _ = pose;
}

/// Half width of the torso at height `t` (0 = hips, 1 = shoulders).
fn torso_half(t: f32, look: &Look, side: bool) -> f32 {
    let (hips, waist, chest) = if side { (3.7, 3.5, 4.1) } else { (5.0, 4.9, 6.1) };
    let b = if side { 1.0 } else { look.build };
    let w = if t < 0.45 { hips + (waist - hips) * (t / 0.45) } else { waist + (chest - waist) * ((t - 0.45) / 0.55) };
    // Rounded shoulders.
    let shoulder_round = if t > 0.86 { (t - 0.86) / 0.14 * 1.6 } else { 0.0 };
    (w - shoulder_round) * b
}

fn draw_torso(l: &mut Layer, look: &Look, pal: &Palette, sk: &Skeleton, view: View) {
    let side = view.side();
    let bottom_y = view.p(sk.hip).y + 2.0;
    let top_y = view.p(sk.chest).y - 1.0;
    let hip_x = view.p(sk.hip).x;
    let chest_x = view.p(sk.chest).x;
    let overalls = look.bottom == Bottom::Overalls;
    let dress = look.bottom == Bottom::Dress;
    let bib_top = 0.62;
    for y in top_y.floor() as i32..=bottom_y.ceil() as i32 {
        let py = y as f32 + 0.5;
        let t = ((bottom_y - py) / (bottom_y - top_y)).clamp(0.0, 1.0);
        let cx = hip_x + (chest_x - hip_x) * t;
        let hw = torso_half(t, look, side);
        for x in (cx - hw - 1.0).floor() as i32..=(cx + hw + 1.0).ceil() as i32 {
            let px = x as f32 + 0.5;
            let dx = (px - cx) / hw;
            if dx.abs() > 1.0 {
                continue;
            }
            let ny = if t > 0.9 { -(t - 0.9) * 6.0 } else if t < 0.08 { 0.4 } else { 0.0 };
            let n = Vec3::new(dx, ny, (1.0 - dx * dx).max(0.0).sqrt());
            // Which fabric covers this pixel?
            let front_face = match view.dir {
                0 => true,
                1 => false,
                _ => dx * view.facing() > -0.25,
            };
            let under_bib = overalls && t < bib_top && (front_face || t < 0.30) && (side || dx.abs() < 0.70 || t < 0.30);
            let ramp = if dress || under_bib || (!overalls && t < 0.16) { &pal.bottom } else { &pal.shirt };
            l.set(x, y, ramp.lit(n));
        }
    }
}

fn draw_torso_details(c: &mut Layer, look: &Look, pal: &Palette, sk: &Skeleton, view: View) {
    let side = view.side();
    let bottom_y = view.p(sk.hip).y + 2.0;
    let top_y = view.p(sk.chest).y - 1.0;
    let h = bottom_y - top_y;
    let hip_x = view.p(sk.hip).x;
    let chest_x = view.p(sk.chest).x;
    let at = |t: f32| (hip_x + (chest_x - hip_x) * t, bottom_y - h * t);
    let gold = Ramp::new(0xE7B847);
    match look.bottom {
        Bottom::Overalls => {
            let (bx, by) = at(0.62);
            if view.dir == 0 {
                // Straps from the bib to the shoulders, brass buttons, bib pocket.
                for s in [-1.0f32, 1.0] {
                    let top = at(0.97);
                    let a = Vec2::new(bx + s * 3.0, by);
                    let b = Vec2::new(top.0 + s * 3.6, top.1);
                    c.line(a, b, pal.bottom.base());
                    c.line(a + Vec2::new(s, 0.0), b + Vec2::new(s, 0.0), pal.bottom.shadow());
                    c.paint((bx + s * 3.0).floor() as i32, by.floor() as i32, gold.light());
                    c.paint((bx + s * 3.0).floor() as i32, by.floor() as i32 + 1, gold.shadow());
                }
                let (px, py) = at(0.44);
                for x in (px - 2.0) as i32..=(px + 1.0) as i32 {
                    c.paint(x, py as i32, pal.bottom.deep());
                }
                c.paint((px - 2.0) as i32, py as i32 + 1, pal.bottom.deep());
                c.paint((px + 1.0) as i32, py as i32 + 1, pal.bottom.deep());
                // Belt-line stitching at the waist.
                let (wx, wy) = at(0.16);
                for x in (wx - 4.0) as i32..=(wx + 4.0) as i32 {
                    if x % 2 == 0 {
                        c.paint(x, wy as i32, pal.bottom.light());
                    }
                }
            } else if view.dir == 1 {
                // Straps crossing on the back.
                let top = at(0.97);
                for s in [-1.0f32, 1.0] {
                    c.line(Vec2::new(bx - s * 2.5, by + 1.0), Vec2::new(top.0 + s * 3.8, top.1), pal.bottom.base());
                }
                c.paint(bx as i32, (by - 0.5) as i32, pal.bottom.shadow());
            } else {
                let top = at(0.97);
                let f = view.facing();
                c.line(Vec2::new(bx + f * 1.6, by), Vec2::new(top.0 - f * 0.4, top.1), pal.bottom.base());
                c.paint((bx + f * 2.0) as i32, by as i32, gold.light());
            }
        }
        Bottom::Pants => {
            let (wx, wy) = at(0.15);
            let belt = Ramp::new(0x5A3A26);
            let hw = torso_half(0.15, look, side);
            for x in (wx - hw) as i32..=(wx + hw) as i32 {
                c.paint(x, wy as i32, belt.base());
            }
            if view.dir == 0 {
                c.paint(wx as i32, wy as i32, gold.light());
            } else if side {
                c.paint((wx + view.facing() * (hw - 1.0)) as i32, wy as i32, gold.base());
            }
        }
        _ => {}
    }
    if let Some(sr) = &pal.scarf {
        // Neckerchief knot under the chin.
        let (nx, ny) = at(0.98);
        if view.dir == 0 {
            c.poly(&[Vec2::new(nx - 3.5, ny - 0.5), Vec2::new(nx + 3.5, ny - 0.5), Vec2::new(nx, ny + 3.5)], sr.base());
            c.line(Vec2::new(nx - 3.0, ny - 0.5), Vec2::new(nx + 2.0, ny - 0.5), sr.light());
            c.set(nx as i32, (ny + 2.5) as i32, sr.shadow());
        } else if view.dir == 1 {
            c.hline((nx - 3.5) as i32, (nx + 3.5) as i32, ny as i32, sr.base());
            c.poly(&[Vec2::new(nx - 2.0, ny), Vec2::new(nx + 2.0, ny), Vec2::new(nx, ny + 2.5)], sr.shadow());
        } else {
            let f = view.facing();
            c.poly(&[Vec2::new(nx - f * 2.5, ny - 0.5), Vec2::new(nx + f * 3.5, ny - 0.5), Vec2::new(nx + f * 2.0, ny + 3.0)], sr.base());
        }
    }
    if let (Some(col), true) = (look.bag_strap, view.dir != 1) {
        let s = Ramp::new(col);
        let a = at(0.98);
        let b = at(0.18);
        let f = if side { view.facing() } else { 1.0 };
        c.line(Vec2::new(a.0 - 4.5 * f, a.1), Vec2::new(b.0 + 4.0 * f, b.1), s.base());
    }
}

fn draw_skirt(l: &mut Layer, look: &Look, pal: &Palette, sk: &Skeleton, view: View, pose: &Pose) {
    let side = view.side();
    let hip = view.p(sk.hip);
    if matches!(look.bottom, Bottom::Skirt | Bottom::Dress) {
        let top = hip.y - 1.0;
        let hem = hip.y + 7.5 + pose.crouch * -1.5;
        let sway = pose.sway * 1.2;
        for y in top.floor() as i32..=hem.ceil() as i32 {
            let t = ((y as f32 + 0.5 - top) / (hem - top)).clamp(0.0, 1.0);
            let hw = if side { 4.2 + t * 2.2 } else { 5.0 + t * 2.8 };
            let cx = hip.x + sway * t;
            for x in (cx - hw).floor() as i32..=(cx + hw).ceil() as i32 {
                let dx = (x as f32 + 0.5 - cx) / hw;
                if dx.abs() > 1.0 {
                    continue;
                }
                // Gentle pleats.
                let pleat = ((x as f32 - cx) * 1.3).sin() * 0.35 * t;
                let n = Vec3::new(dx + pleat, 0.15, (1.0 - dx * dx).max(0.0).sqrt());
                l.set(x, y, pal.bottom.lit(n));
            }
        }
    }
}

/// Apron or pinafore over the front of the torso and skirt.
fn draw_apron(l: &mut Layer, ar: &Ramp, sk: &Skeleton, view: View) {
    let side = view.side();
    let hip = view.p(sk.hip);
    let top = view.p(sk.chest).y + 2.5;
    let hem = hip.y + 6.5;
    let cx = if side { hip.x + view.facing() * 2.6 } else { hip.x };
    for y in top as i32..=hem as i32 {
        let t = (y as f32 - top) / (hem - top);
        // Bib narrower than the skirt part.
        let hw = if side { 1.8 + t * 0.6 } else if t < 0.42 { 3.0 } else { 4.4 + (t - 0.42) * 1.6 };
        for x in (cx - hw).round() as i32..=(cx + hw).round() as i32 {
            let dx = (x as f32 + 0.5 - cx) / (hw + 0.5);
            l.set(x, y, ar.lit(Vec3::new(dx * 0.7, 0.1, 1.0)));
        }
    }
    if !side {
        // Waist tie and a pocket.
        let wy = (top + (hem - top) * 0.42) as i32;
        for x in (cx - 4.4) as i32..=(cx + 4.4) as i32 {
            l.paint(x, wy, ar.shadow());
        }
        let py = (hem - 3.0) as i32;
        for x in (cx - 2.0) as i32..=(cx + 2.0) as i32 {
            l.paint(x, py, ar.shadow());
        }
        l.paint((cx - 2.0) as i32, py + 1, ar.shadow());
        l.paint((cx + 2.0) as i32, py + 1, ar.shadow());
    }
}

fn draw_arm(l: &mut Layer, look: &Look, pal: &Palette, sk: &Skeleton, view: View, right: bool) {
    let (sh, el, hand) = if right { (sk.sh_r, sk.elbow_r, sk.hand_r) } else { (sk.sh_l, sk.elbow_l, sk.hand_l) };
    let dim = view.depth((el + hand) * 0.5) < -1.2;
    let shirt = if dim { darker(&pal.shirt) } else { pal.shirt };
    let skin = if dim { darker(&pal.skin) } else { pal.skin };
    let (s2, e2, h2) = (view.p(sh), view.p(el), view.p(hand));
    l.capsule2(s2, e2, 2.4, 2.1, &shirt);
    let fore = if look.rolled_sleeves { &skin } else { &shirt };
    let cuff_at = if look.rolled_sleeves { e2 + (h2 - e2) * 0.12 } else { e2 + (h2 - e2) * 0.82 };
    l.capsule2(e2, h2, 2.0, 1.8, fore);
    // Rolled cuff or sleeve cuff.
    l.capsule(cuff_at, cuff_at + (h2 - e2).normalize_or_zero() * 0.6, 2.2, &shirt);
    l.ellipsoid(h2 + Vec2::new(0.0, 0.3), Vec2::new(2.1, 2.0), &skin);
    // Knuckle line.
    l.paint(h2.x.floor() as i32, (h2.y + 1.3).floor() as i32, skin.shadow());
}

fn darker(r: &Ramp) -> Ramp {
    let mut out = *r;
    for i in 1..6 {
        out.0[i] = mix(r.0[i], r.0[i - 1], 0.45);
    }
    out
}

/// Head volume, hair and ears (the face is painted afterwards on the canvas).
fn draw_head(l: &mut Layer, look: &Look, pal: &Palette, sk: &Skeleton, view: View, pose: &Pose) {
    let c = view.p(sk.head);
    let side = view.side();
    let f = view.facing();
    let r = Vec2::new(if side { 6.9 } else { 7.3 }, 6.9);
    // Neck.
    let nk = view.p(sk.neck);
    l.capsule(nk + Vec2::new(0.0, 1.0), Vec2::new(c.x, c.y + 4.0), 2.2, &pal.skin);
    // Face volume (flatter at the front).
    l.ellipsoid_tilt(c, r, &pal.skin, Vec3::new(0.0, 0.0, 0.25));
    // Ears.
    if side {
        l.ellipsoid(Vec2::new(c.x - f * 1.2, c.y + 0.8), Vec2::new(1.4, 1.9), &pal.skin);
    } else if !matches!(look.hair_style, HairStyle::Long | HairStyle::Bob) {
        for s in [-1.0f32, 1.0] {
            l.ellipsoid(Vec2::new(c.x + s * 7.0, c.y + 1.0), Vec2::new(1.3, 1.7), &pal.skin);
        }
    }
    draw_hair(l, look, pal, c, r, view, pose);
    if let Some(br) = &pal.beard {
        let by = c.y + 3.0;
        if view.dir == 0 {
            l.ellipsoid(Vec2::new(c.x, by + 1.2), Vec2::new(5.2, 3.4), br);
            // Mouth gap.
            l.hline(c.x as i32 - 1, c.x as i32, (by + 0.6) as i32, pal.skin.shadow());
        } else if side {
            l.ellipsoid(Vec2::new(c.x + f * 2.2, by + 1.0), Vec2::new(3.6, 3.0), br);
        }
    }
}

fn draw_hair(l: &mut Layer, look: &Look, pal: &Palette, c: Vec2, r: Vec2, view: View, pose: &Pose) {
    let hr = &pal.hair;
    let lag = pose.hair_lag;
    let side = view.side();
    let f = view.facing();
    let hat = look.hat != Hat::None;
    // Hair volume slightly larger than the skull, shaded as its own ellipsoid.
    let hc = Vec2::new(c.x - if side { f * 0.8 } else { 0.0 }, c.y - 0.9 + lag * 0.2);
    let hrad = Vec2::new(r.x + 0.9, r.y + 0.6);
    let x0 = (hc.x - hrad.x - 4.0).floor() as i32;
    let x1 = (hc.x + hrad.x + 4.0).ceil() as i32;
    let y0 = (hc.y - hrad.y - 1.0).floor() as i32;
    let y1 = (hc.y + hrad.y + 12.0).ceil() as i32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let d = (p - hc) / hrad;
            let in_skull = d.length_squared() <= 1.0;
            let dy = p.y - c.y; // relative to face centre (+ down)
            let dx = p.x - c.x;
            let covered = match view.dir {
                0 => {
                    // Fringe line across the forehead, side locks over the temples.
                    let fringe = fringe_front(look.hair_style, dx) - 1.0;
                    let temple = dx.abs() > r.x - 1.6 && dy < 2.0 + side_lock(look.hair_style);
                    in_skull && (dy < fringe || temple)
                }
                1 => in_skull && dy < 4.5,
                _ => {
                    // Profile: hair on the back half and top, a fringe at the front.
                    let fx = dx * f; // + towards the face
                    let back = fx < -0.6 && dy < 4.0 + side_lock(look.hair_style);
                    let top = dy < fringe_side(look.hair_style, fx) - 1.0;
                    in_skull && (back || top)
                }
            };
            if covered && !(look.hair_style == HairStyle::Balding && dy < -3.2 && dx.abs() < 4.0) {
                let n = Vec3::new(d.x, d.y, (1.0 - d.length_squared().min(1.0)).sqrt());
                let mut col = hr.lit(n);
                // Strand texture: occasional darker strands.
                if noise(x, y / 2, 7).is_multiple_of(9) {
                    col = hr.shadow();
                }
                l.set(x, y, col);
            }
        }
    }
    // Style-specific volume outside the skull.
    match look.hair_style {
        HairStyle::Tousled if !hat || view.dir == 1 => {
            for (ox, oy, rx) in [(-4.0, -6.0, 2.2), (0.5, -7.0, 2.6), (4.2, -5.6, 2.0)] {
                l.ellipsoid(Vec2::new(hc.x + ox, hc.y + oy + 0.8), Vec2::new(rx, 1.8), hr);
            }
        }
        HairStyle::Ponytail => {
            let swing = pose.sway * 1.5 + lag * 0.4;
            let (a, b) = match view.dir {
                0 => (Vec2::new(c.x + 4.5, c.y - 3.0), Vec2::new(c.x + 6.5 + swing, c.y + 6.0)),
                1 => (Vec2::new(c.x, c.y - 4.0), Vec2::new(c.x + swing, c.y + 7.5)),
                _ => (Vec2::new(c.x - f * 5.0, c.y - 3.5), Vec2::new(c.x - f * (8.0 + swing.abs()), c.y + 5.0 + lag)),
            };
            l.capsule2(a, b, 2.6, 1.4, hr);
            if view.dir != 0 {
                let band = Ramp::new(look.hat_band);
                l.ellipsoid(a + (b - a) * 0.12, Vec2::new(1.6, 1.4), &band);
            }
        }
        HairStyle::LowTail => {
            if view.dir != 0 {
                let (a, b) = if view.dir == 1 { (Vec2::new(c.x, c.y + 3.0), Vec2::new(c.x + pose.sway, c.y + 9.0)) } else { (Vec2::new(c.x - f * 5.5, c.y + 3.0), Vec2::new(c.x - f * 6.5, c.y + 8.5 + lag)) };
                l.capsule2(a, b, 1.8, 1.2, hr);
            }
        }
        HairStyle::Long => {
            // Hair falling to the shoulder blades.
            let (x0, x1) = match view.dir {
                0 => (c.x - r.x - 0.8, c.x + r.x + 0.8),
                1 => (c.x - r.x - 0.5, c.x + r.x + 0.5),
                _ => {
                    let back = c.x - f * (r.x - 0.5);
                    (back.min(c.x - f * 1.0), back.max(c.x - f * 1.0))
                }
            };
            let top = c.y + 1.0;
            let bottom = c.y + 10.0 + lag * 0.5;
            for y in top as i32..=bottom as i32 {
                for x in x0 as i32..=x1 as i32 {
                    if view.dir == 0 && (x as f32 - c.x).abs() < r.x - 1.2 {
                        continue; // the face
                    }
                    let dx = ((x as f32 + 0.5 - (x0 + x1) * 0.5) / ((x1 - x0) * 0.5 + 0.5)).clamp(-1.0, 1.0);
                    let wave = (y as f32 * 0.9 + x as f32).sin() * 0.2;
                    l.set(x, y, hr.lit(Vec3::new(dx + wave, 0.25, 0.8)));
                }
            }
        }
        HairStyle::Bob => {
            let bottom = c.y + 4.5;
            for s in [-1.0f32, 1.0] {
                if view.dir == 0 || view.dir == 1 || s * f < 0.0 {
                    let x = if side { c.x - f * 4.0 } else { c.x + s * 6.6 };
                    l.capsule2(Vec2::new(x, c.y - 2.0), Vec2::new(x + s * 0.4, bottom), 2.2, 2.0, hr);
                }
            }
        }
        _ => {}
    }
}

/// Distance from the face centre to the bottom of the fringe, per column (front view).
fn fringe_front(style: HairStyle, dx: f32) -> f32 {
    let i = (dx + 8.0).floor() as i32;
    match style {
        HairStyle::Tousled => [-1.6, -1.6, -2.0, -1.0, -1.8, -2.6, -1.2, -2.0, -2.4, -1.4, -2.2, -1.8, -2.6, -1.6, -1.8, -1.6][i.clamp(0, 15) as usize],
        HairStyle::Bob => -1.0,
        HairStyle::Neat => -2.6 + (dx + 3.0).max(0.0) * 0.12,
        HairStyle::Balding => -3.0,
        HairStyle::Ponytail => [-2.0, -2.0, -2.2, -1.6, -1.2, -1.8, -2.6, -3.0, -3.0, -2.6, -2.2, -1.6, -1.4, -1.8, -2.0, -2.0][i.clamp(0, 15) as usize],
        _ => -2.2 + (dx * 0.9).sin() * 0.5,
    }
}

fn fringe_side(style: HairStyle, fx: f32) -> f32 {
    match style {
        HairStyle::Bob => -0.8 - fx.max(0.0) * 0.25,
        HairStyle::Balding => -3.0,
        _ => -1.8 - fx.max(0.0) * 0.32 + (fx * 1.7).sin() * 0.4,
    }
}

fn side_lock(style: HairStyle) -> f32 {
    match style {
        HairStyle::Bob | HairStyle::Long => 3.5,
        HairStyle::Ponytail => 1.0,
        HairStyle::Balding => 0.5,
        _ => 0.0,
    }
}

fn draw_face(c: &mut Layer, look: &Look, pal: &Palette, sk: &Skeleton, view: View, pose: &Pose) {
    if view.dir == 1 {
        return;
    }
    let h = view.p(sk.head);
    let eye_y = (h.y + 0.9).floor() as i32;
    let white = rgb(0xFFFFFF);
    let eye = pal.eyes;
    let brow = pal.hair.deep();
    let blush = [236, 120, 132, 150];
    let mouth_col = rgb(0x8A3B3E);
    let eye_px = |c: &mut Layer, x: i32, eyes: Eyes| match eyes {
        Eyes::Open | Eyes::Wide => {
            let tall = if eyes == Eyes::Wide { 4 } else { 3 };
            for dy in 0..tall {
                c.paint(x, eye_y - (tall - 3) + dy, eye);
                c.paint(x + 1, eye_y - (tall - 3) + dy, if dy == 0 { eye } else { mix(eye, rgb(look.eyes | 0x303030), 0.3) });
            }
            c.paint(x, eye_y - (tall - 3), white);
            if look.lashes {
                c.paint(x - 1, eye_y, eye);
            }
        }
        Eyes::Focus => {
            c.paint(x, eye_y + 1, eye);
            c.paint(x + 1, eye_y + 1, eye);
            c.paint(x, eye_y + 2, eye);
            c.paint(x + 1, eye_y + 2, eye);
        }
        Eyes::Closed => {
            c.paint(x, eye_y + 2, eye);
            c.paint(x + 1, eye_y + 2, eye);
        }
        Eyes::Happy => {
            c.paint(x, eye_y + 1, eye);
            c.paint(x + 1, eye_y + 1, eye);
            c.paint(x - 1, eye_y + 2, eye);
            c.paint(x + 2, eye_y + 2, eye);
        }
    };
    if view.dir == 0 {
        let lx = (h.x - 3.6).floor() as i32;
        let rx = (h.x + 1.6).floor() as i32;
        eye_px(c, lx, pose.eyes);
        eye_px(c, rx, pose.eyes);
        let by = eye_y - if pose.eyes == Eyes::Focus { 0 } else { 2 } - if pose.eyes == Eyes::Wide { 1 } else { 0 };
        if look.hat == Hat::None || look.hair_style == HairStyle::Balding {
            for (x0, x1) in [(lx - 1, lx + 1), (rx, rx + 2)] {
                for x in x0..=x1 {
                    c.paint(x, by, brow);
                }
            }
        }
        // Cheeks and nose.
        c.paint(lx - 1, eye_y + 3, blush);
        c.paint(lx, eye_y + 3, blush);
        c.paint(rx + 1, eye_y + 3, blush);
        c.paint(rx + 2, eye_y + 3, blush);
        c.paint(h.x.floor() as i32, eye_y + 3, pal.skin.shadow());
        if look.glasses {
            let g = rgb(0x3A3440);
            for x0 in [lx - 1, rx - 1] {
                c.paint(x0, eye_y, g);
                c.paint(x0 + 3, eye_y, g);
                c.paint(x0 + 1, eye_y - 1, g);
                c.paint(x0 + 2, eye_y - 1, g);
                c.paint(x0 + 1, eye_y + 3, g);
                c.paint(x0 + 2, eye_y + 3, g);
            }
        }
        if pal.beard.is_none() {
            let my = eye_y + 5;
            let mx = h.x.floor() as i32;
            match pose.mouth {
                Mouth::Smile => {
                    c.paint(mx - 1, my, mouth_col);
                    c.paint(mx, my + 1, mouth_col);
                    c.paint(mx + 1, my, mouth_col);
                }
                Mouth::Neutral => {
                    c.paint(mx - 1, my, mouth_col);
                    c.paint(mx, my, mouth_col);
                }
                Mouth::Open | Mouth::Chew => {
                    c.paint(mx - 1, my, mouth_col);
                    c.paint(mx, my, mouth_col);
                    c.paint(mx - 1, my + 1, rgb(0x5A2028));
                    c.paint(mx, my + 1, rgb(0xC85A60));
                }
                Mouth::Effort => {
                    c.paint(mx - 1, my, mouth_col);
                    c.paint(mx, my, white);
                    c.paint(mx + 1, my, mouth_col);
                }
            }
        }
    } else {
        let f = view.facing();
        let ex = (h.x + f * 3.4).floor() as i32 - if f < 0.0 { 1 } else { 0 };
        match pose.eyes {
            Eyes::Open | Eyes::Wide => {
                for dy in 0..3 {
                    c.paint(ex, eye_y + dy, eye);
                }
                c.paint(ex, eye_y, white);
            }
            Eyes::Focus => {
                c.paint(ex, eye_y + 1, eye);
                c.paint(ex, eye_y + 2, eye);
            }
            Eyes::Closed => c.paint(ex, eye_y + 2, eye),
            Eyes::Happy => {
                c.paint(ex, eye_y + 1, eye);
                c.paint(ex + f as i32, eye_y + 2, eye);
            }
        }
        c.paint(ex - f as i32, eye_y + 3, blush);
        // Nose bump past the profile, mouth at the front.
        let nose_x = (h.x + f * 7.2).floor() as i32;
        c.set(nose_x, eye_y + 2, pal.skin.base());
        c.set(nose_x, eye_y + 3, pal.skin.shadow());
        if pal.beard.is_none() {
            let mx = (h.x + f * 5.6).floor() as i32;
            c.paint(mx, eye_y + 5, mouth_col);
            if matches!(pose.mouth, Mouth::Open | Mouth::Chew | Mouth::Effort) {
                c.paint(mx, eye_y + 6, rgb(0x5A2028));
            }
        }
        if look.glasses {
            let g = rgb(0x3A3440);
            c.paint(ex - f as i32, eye_y, g);
            c.paint(ex + f as i32, eye_y, g);
            c.paint(ex - 2 * f as i32, eye_y, g);
        }
    }
}

fn draw_hat(l: &mut Layer, look: &Look, pal: &Palette, sk: &Skeleton, view: View, pose: &Pose) {
    let h = view.p(sk.head);
    let side = view.side();
    let f = view.facing();
    let lag = pose.hair_lag * 0.6;
    match look.hat {
        Hat::Straw => {
            let brim_c = Vec2::new(h.x + if side { f * 0.6 } else { 0.0 }, h.y - 4.4 + lag);
            let brim_r = if side { Vec2::new(10.8, 2.4) } else { Vec2::new(11.6, 3.4) };
            // Brim: flat disc, lit from above; the underside shows at the front edge.
            l.ellipsoid_tilt(brim_c, brim_r, &pal.hat, Vec3::new(0.0, -0.9, 0.2));
            let crown_c = Vec2::new(brim_c.x - if side { f * 0.6 } else { 0.0 }, brim_c.y - 3.2);
            l.ellipsoid(crown_c, Vec2::new(6.4, 4.4), &pal.hat);
            // Woven straw: alternate light/shadow pixels in rows.
            for y in (brim_c.y - 8.0) as i32..=(brim_c.y + brim_r.y) as i32 {
                for x in (brim_c.x - brim_r.x) as i32..=(brim_c.x + brim_r.x) as i32 {
                    let p = l.get(x, y);
                    if p[3] == 0 {
                        continue;
                    }
                    if (x + y * 2).rem_euclid(4) == 0 {
                        l.set(x, y, mix(p, pal.hat.hi(), 0.45));
                    } else if (x * 3 + y).rem_euclid(7) == 0 {
                        l.set(x, y, mix(p, pal.hat.shadow(), 0.6));
                    }
                }
            }
            // Red band around the base of the crown.
            let by = crown_c.y + 2.2;
            for y in by as i32..=(by + 1.0) as i32 {
                for x in (crown_c.x - 6.2) as i32..=(crown_c.x + 6.2) as i32 {
                    let dx = (x as f32 + 0.5 - crown_c.x) / 6.4;
                    if dx.abs() <= 1.0 {
                        l.set(x, y, pal.band.lit(Vec3::new(dx, 0.0, (1.0 - dx * dx).sqrt())));
                    }
                }
            }
            // Front rim of the brim catches light.
            if !side {
                let ry = (brim_c.y + brim_r.y - 0.5) as i32;
                for x in (brim_c.x - brim_r.x + 3.0) as i32..=(brim_c.x + brim_r.x - 3.0) as i32 {
                    l.paint(x, ry, pal.hat.shadow());
                }
            }
        }
        Hat::Cap => {
            let crown_c = Vec2::new(h.x, h.y - 4.0 + lag);
            l.ellipsoid(crown_c, Vec2::new(7.6, 4.6), &pal.hat);
            let band_y = crown_c.y + 3.0;
            for x in (crown_c.x - 7.4) as i32..=(crown_c.x + 7.4) as i32 {
                l.set(x, band_y as i32, pal.hat.shadow());
            }
            // Visor towards the facing direction.
            match view.dir {
                0 => l.ellipsoid_tilt(Vec2::new(crown_c.x, band_y + 1.2), Vec2::new(6.0, 1.8), &pal.band, Vec3::new(0.0, -0.6, 0.3)),
                1 => {}
                _ => l.capsule2(Vec2::new(crown_c.x + f * 4.0, band_y + 0.5), Vec2::new(crown_c.x + f * 9.0, band_y + 1.0), 1.4, 1.0, &pal.band),
            }
            l.ellipsoid(Vec2::new(crown_c.x, crown_c.y - 4.0), Vec2::new(1.0, 0.8), &pal.band);
        }
        Hat::None => {}
    }
}

/// Darkens the face pixels that sit just under the hat brim.
fn shade_under_hat(canvas: &mut Layer, hat: &Layer, pal: &Palette) {
    let skin = pal.skin;
    let w = canvas.w;
    for y in 1..canvas.h {
        for x in 0..w {
            if hat.opaque(x, y) {
                continue;
            }
            let above = hat.opaque(x, y - 1) || (y >= 2 && hat.opaque(x, y - 2));
            if !above {
                continue;
            }
            let p = canvas.get(x, y);
            if p[3] == 0 {
                continue;
            }
            // Only skin and hair get the soft shadow.
            if p == skin.base() || p == skin.light() || p == skin.hi() {
                canvas.set(x, y, skin.shadow());
            } else if p != skin.shadow() && p != skin.deep() {
                canvas.set(x, y, scale(p, 0.86));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pixelart::{anim::pose, Clip, Extra};

    /// Every clip that holds a tool keeps it in the solved right hand, in every frame, facing
    /// every way, for every look (the arm never "lets go" or reaches past its length).
    #[test]
    fn tools_stay_in_the_hand_in_every_frame_and_direction() {
        let clips = [
            Clip::Hoe, Clip::Axe, Clip::Pickaxe, Clip::Scythe, Clip::Water, Clip::Plant, Clip::Harvest, Clip::Interact,
            Clip::Care, Clip::Shear, Clip::Milk, Clip::Eat, Clip::Cast, Clip::FishWait, Clip::FishBite, Clip::FishReel, Clip::Catch,
        ];
        let mut worst = (0.0f32, String::new());
        let mut held = 0;
        for clip in clips {
            for f in 0..clip.frames().len() as u8 {
                for dir in 0..4 {
                    for tier in [1, 5] {
                        let p = pose(clip, f, dir, Extra { tier, blink: false });
                        let Some(tool) = p.tool else { continue };
                        if tool.kind == ToolKind::Bucket {
                            // The milk pail is set down under the udder while both hands milk.
                            assert!(tool.grip.y <= 4.0, "{clip:?} frame {f}: the pail should stand on the ground");
                            continue;
                        }
                        held += 1;
                        let sk = solve(&p, &Look::farmer());
                        let gap = (sk.hand_r - tool.grip).length();
                        if gap > worst.0 {
                            worst = (gap, format!("{clip:?} frame {f} dir {dir} tier {tier}"));
                        }
                    }
                }
            }
        }
        assert!(held > 200, "tool clips should hold their tool ({held} poses)");
        assert!(worst.0 < 0.75, "the hand is {:.2}px from the grip at {}", worst.0, worst.1);
    }
}
