//! Prosta fizyka rzutu kośćmi w tacce (krok 12b.7, poprawka po bramce: "wygląda jak
//! ustawienie"). Wynik zna rdzeń przed animacją; tu liczymy tylko, jak kości lecą i się toczą.
//!
//! Rzut jest symulowany z góry, w chwili przyjścia wyniku: bryły sztywne (ośmiościany) z
//! grawitacją, odbiciami od wyściółki i rantów (impulsy z tarciem w wierzchołkach) i od siebie
//! nawzajem (pionowe walce, więc kości się nie piętrzą). Kości startują z ręki nad bliższym
//! rantem z losowym położeniem, kierunkiem, prędkością i obrotem; każda uspokaja się w swoim
//! czasie. Na koniec ruch zbiega łagodnie (ułamek sekundy) do dokładnego leżenia na ściance,
//! na której kość się zatrzymała.
//!
//! Trafienie w wynik bez przeskoku: ośmiościan ma 24 obroty własne (grupa obrotów sześcianu),
//! a każdą ściankę da się nimi przenieść na każdą inną. Siatkę kości obracamy więc na stałe
//! (w układzie kości) obrotem `face_turn`, który kładzie wylosowaną ściankę tam, gdzie w symulacji
//! wypadła ścianka górna. Bryła po takim obrocie jest ta sama, więc tor z symulacji pasuje
//! do niej co do milimetra, a górna ścianka na końcu to wynik z rdzenia.
//!
//! Losowość jest kosmetyczna i lokalna (ziarno z numeru rzutu, więc zrzuty są powtarzalne);
//! nic z tego nie idzie przez sieć ani do logu. Bez zależności od Bevy poza typami `glam`.

use bevy::math::{Mat3, Quat, Vec3};

/// Odległość wierzchołka od środka bryły symulacji (mm).
pub const SIM_RADIUS: f32 = 19.0;
/// Wnętrze tacki (mm): połowa szerokości (X) i głębokości (Z, +Z do gracza).
pub const HALF_W: f32 = 85.0;
pub const HALF_D: f32 = 58.0;
/// Najwyżej tak wysoko (mm nad wyściółką) bywa środek kości: kość nie wylatuje ponad tackę
/// (strop odbija ją w dół), więc w kadrze kamery tacki jest zawsze cała.
pub const MAX_HEIGHT: f32 = 44.0;
/// Próbki toru na sekundę.
pub const FPS: f32 = 60.0;
/// Kroki symulacji na próbkę.
const SUBSTEPS: usize = 5;
/// Grawitacja (mm/s^2; mniej niż 9810: kości lecą odrobinę wolniej, widać je dłużej).
const GRAVITY: f32 = 3200.0;
/// Odbicie od wyściółki i od rantu, tarcie.
const RESTITUTION_FLOOR: f32 = 0.6;
const RESTITUTION_WALL: f32 = 0.8;
const FRICTION: f32 = 0.9;
/// Tarcie o rant (gładkie drewno): mniejsze, rant nie zjada obrotów.
const WALL_FRICTION: f32 = 0.25;
/// Styk wolniejszy niż tyle (mm/s) nie odbija (kość nie drży na wyściółce); szybsze odbijają,
/// więc kość "klekocze" przez krawędzie zamiast od razu się zatrzymać.
const BOUNCE_MIN_SPEED: f32 = 15.0;
/// Kości jako pionowe walce w zderzeniach ze sobą (promień ok. obrysu leżącej kości).
const DIE_GAP_RADIUS: f32 = 15.5;
const RESTITUTION_DICE: f32 = 0.4;
/// Wygaszanie obrotu i poślizgu przy styku z wyściółką (1/s) i dodatkowe po `SOFT_AFTER`
/// sekundach lotu danej kości (rośnie liniowo), żeby każda stanęła przed `MAX_SECONDS`.
const CONTACT_DAMPING: f32 = 0.0;
/// Tarcie skrętne wyściółki (1/s): obrót wokół pionu przy styku gaśnie szybciej, więc energia
/// idzie w koziołkowanie przez krawędzie, a nie w kręcenie się na ściance.
const TWIST_DAMPING: f32 = 3.0;
const SOFT_AFTER: f32 = 1.5;
const SOFT_DAMPING: f32 = 9.0;
/// Najdłuższa symulacja (s) i czas dojścia do dokładnego leżenia na ściance (s).
pub const MAX_SECONDS: f32 = 2.3;
const SETTLE_BLEND: f32 = 0.12;
/// Kość stoi: prędkość (mm/s) i obrót (rad/s) poniżej progów przez `REST_HOLD` s, płasko.
const REST_SPEED: f32 = 40.0;
const REST_SPIN: f32 = 6.0;
const REST_HOLD: f32 = 0.08;

/// Wierzchołki ośmiościanu w układzie kości.
const VERTS: [Vec3; 6] = [
    Vec3::X,
    Vec3::NEG_X,
    Vec3::Y,
    Vec3::NEG_Y,
    Vec3::Z,
    Vec3::NEG_Z,
];

/// Wysokość środka kości leżącej na ściance.
pub fn rest_height() -> f32 {
    SIM_RADIUS / 3f32.sqrt()
}

/// Generator z ziarna (splitmix64).
#[derive(Debug, Clone)]
pub struct SimRng(pub u64);

impl SimRng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * ((self.next() >> 40) as f32 / (1u64 << 24) as f32)
    }

    /// Kierunek jednostajnie na sferze.
    fn unit(&mut self) -> Vec3 {
        let z = self.range(-1.0, 1.0);
        let a = self.range(0.0, std::f32::consts::TAU);
        let r = (1.0 - z * z).max(0.0).sqrt();
        Vec3::new(r * a.cos(), r * a.sin(), z)
    }

    /// Obrót jednostajnie losowy.
    fn rotation(&mut self) -> Quat {
        let (u1, u2, u3) = (
            self.range(0.0, 1.0),
            self.range(0.0, std::f32::consts::TAU),
            self.range(0.0, std::f32::consts::TAU),
        );
        let (a, b) = ((1.0 - u1).sqrt(), u1.sqrt());
        Quat::from_xyzw(a * u2.sin(), a * u2.cos(), b * u3.sin(), b * u3.cos()).normalize()
    }
}

/// Stan początkowy kości w rzucie.
#[derive(Debug, Clone, Copy)]
pub struct Launch {
    pub pos: Vec3,
    pub rot: Quat,
    pub vel: Vec3,
    pub spin: Vec3,
    /// Wylot z ręki po tylu sekundach (kości lecą garścią, nie naraz).
    pub delay: f32,
}

/// Tor kości: próbki co `1 / FPS` s (środek w układzie tacki, obrót bryły symulacji); ostatnia
/// próbka to dokładne leżenie na ściance.
#[derive(Debug, Clone, Default)]
pub struct Track {
    pub frames: Vec<(Vec3, Quat)>,
    /// Wylot z ręki (s): wcześniej kości nie widać.
    pub launch: f32,
    /// Najmocniejsze uderzenie z danej klatki. Pomijamy drgania leżącej kości.
    pub impacts: Vec<Impact>,
}

#[derive(Debug, Clone, Copy)]
pub struct Impact {
    /// Czas od początku całego rzutu, wraz z opóźnieniem wylotu (s).
    pub time: f32,
    /// Prędkość zbliżania wzdłuż normalnej przed odbiciem (mm/s).
    pub speed: f32,
}

impl Track {
    pub fn duration(&self) -> f32 {
        (self.frames.len().max(1) - 1) as f32 / FPS
    }

    /// Położenie i obrót w chwili `t` (przed startem: pierwsza próbka).
    pub fn sample(&self, t: f32) -> (Vec3, Quat) {
        let Some(last) = self.frames.last() else {
            return (Vec3::ZERO, Quat::IDENTITY);
        };
        let x = (t * FPS).max(0.0);
        // Także `t` = `f32::MAX` (tryb zrzutu: stan końcowy).
        if !x.is_finite() || x >= (self.frames.len() - 1) as f32 {
            return *last;
        }
        let i = x.floor() as usize;
        let (a, b) = (self.frames[i], self.frames[i + 1]);
        let f = x - i as f32;
        (a.0.lerp(b.0, f), a.1.slerp(b.1, f))
    }

    pub fn end(&self) -> (Vec3, Quat) {
        self.frames
            .last()
            .copied()
            .unwrap_or((Vec3::ZERO, Quat::IDENTITY))
    }
}

/// Rzut `n` kości z ręki: garść nad bliższym rantem (strona gracza), lot w głąb tacki pod
/// losowym kątem, z losową prędkością i obrotem. Każdy rzut (inne ziarno) wygląda inaczej:
/// miejsce i kierunek wyrzutu, siła, rozrzut garści, obroty, opóźnienia.
pub fn throw(n: usize, rng: &mut SimRng) -> Vec<Launch> {
    // Rzut jako całość: skąd (x przy bliższym rancie) i dokąd (kąt od osi tacki), jak mocno.
    let from_x = rng.range(-0.55, 0.55) * HALF_W;
    let angle = rng.range(-0.7, 0.7) - from_x / HALF_W * 0.35;
    let dir = Vec3::new(angle.sin(), 0.0, -angle.cos());
    let speed = rng.range(500.0, 900.0);
    let lift = rng.range(-150.0, 60.0);
    let spin_power = rng.range(55.0, 85.0);
    let gap = 2.0 * DIE_GAP_RADIUS + 1.0;
    let (lx, lz) = (HALF_W - DIE_GAP_RADIUS, HALF_D - DIE_GAP_RADIUS);
    let mut out: Vec<Launch> = Vec::with_capacity(n);
    for i in 0..n {
        // Garść tuż nad rantem od strony gracza, kości obok siebie (bez nachodzenia); przy wielu
        // kościach garść sięga dalej w głąb tacki.
        let mut best = (Vec3::ZERO, -1.0f32);
        for attempt in 0..60 {
            let spread = 20.0 + 4.0 * n as f32 + attempt as f32 * 2.0;
            let p = Vec3::new(
                (from_x + rng.range(-spread, spread)).clamp(-lx, lx),
                rng.range(32.0, MAX_HEIGHT - 2.0),
                (HALF_D - DIE_GAP_RADIUS - rng.range(0.0, 10.0 + 6.0 * n as f32)).clamp(-lz, lz),
            );
            let room = out
                .iter()
                .map(|o| Vec3::new(o.pos.x - p.x, 0.0, o.pos.z - p.z).length())
                .fold(f32::MAX, f32::min);
            if room > best.1 {
                best = (p, room);
            }
            if room >= gap {
                break;
            }
        }
        let jitter = Vec3::new(rng.range(-0.25, 0.25), 0.0, rng.range(-0.25, 0.25));
        let vel = (dir + jitter).normalize() * speed * rng.range(0.8, 1.15)
            + Vec3::Y * (lift + rng.range(-60.0, 60.0));
        out.push(Launch {
            pos: best.0,
            rot: rng.rotation(),
            vel,
            spin: rng.unit() * spin_power * rng.range(0.6, 1.3),
            delay: rng.range(0.0, 0.03) + i as f32 * rng.range(0.005, 0.025),
        });
    }
    out
}

/// Przerzut: kości podskakują z miejsc, w których leżą, z nowym obrotem i pchnięciem.
pub fn rethrow(from: &[Vec3], rng: &mut SimRng) -> Vec<Launch> {
    from.iter()
        .enumerate()
        .map(|(i, p)| {
            let a = rng.range(0.0, std::f32::consts::TAU);
            let push = rng.range(120.0, 320.0);
            Launch {
                pos: Vec3::new(p.x, rest_height() + rng.range(10.0, 20.0), p.z),
                rot: rng.rotation(),
                vel: Vec3::new(a.cos() * push, rng.range(250.0, 450.0), a.sin() * push),
                spin: rng.unit() * rng.range(10.0, 22.0),
                delay: i as f32 * 0.02,
            }
        })
        .collect()
}

/// Bryła w symulacji.
struct Body {
    p: Vec3,
    v: Vec3,
    q: Quat,
    w: Vec3,
    /// Czas od wylotu (s); ujemny przed wylotem.
    age: f32,
    /// Ile czasu spełnia warunki spoczynku.
    still: f32,
    frozen: bool,
    on_floor: bool,
    impact: f32,
}

const MASS: f32 = 1.0;
const INERTIA_FACTOR: f32 = 1.2;

fn inertia() -> f32 {
    // Pełny ośmiościan |x|+|y|+|z| <= a ma I = m a^2 / 5; bierzemy więcej (masa jak przy
    // ściankach): przewrót przez krawędź traci wtedy mniej energii i kość koziołkuje dłużej.
    MASS * SIM_RADIUS * SIM_RADIUS * INERTIA_FACTOR
}

/// Impuls w punkcie styku `r` (względem środka) wzdłuż normalnej `n`; `pen` = zagłębienie.
fn contact(b: &mut Body, r: Vec3, n: Vec3, pen: f32, e: f32, mu: f32) {
    let inv_i = 1.0 / inertia();
    let vp = b.v + b.w.cross(r);
    let vn = vp.dot(n);
    if vn < 0.0 {
        b.impact = b.impact.max(-vn);
        let rn = r.cross(n);
        let k = 1.0 / MASS + rn.length_squared() * inv_i;
        // Przy małych prędkościach bez odbicia (kość nie drży na wyściółce).
        let e = if vn > -BOUNCE_MIN_SPEED { 0.0 } else { e };
        let j = -(1.0 + e) * vn / k;
        b.v += n * (j / MASS);
        b.w += rn * (j * inv_i);
        // Tarcie Coulomba.
        let vp = b.v + b.w.cross(r);
        let vt = vp - n * vp.dot(n);
        let vt_len = vt.length();
        if vt_len > 1e-4 {
            let t = vt / vt_len;
            let rt = r.cross(t);
            let kt = 1.0 / MASS + rt.length_squared() * inv_i;
            let jt = (vt_len / kt).min(mu * j);
            b.v -= t * (jt / MASS);
            b.w -= rt * (jt * inv_i);
        }
    }
    // Wypchnięcie z przeszkody (bez dodawania prędkości).
    b.p += n * pen * 0.8;
}

/// Ścianka (oktant) bryły skierowana najbardziej w dół przy obrocie `q`: jej normalna w układzie
/// kości.
pub fn down_face(q: Quat) -> Vec3 {
    let mut best = Vec3::ZERO;
    let mut low = f32::MAX;
    for sx in [-1.0f32, 1.0] {
        for sy in [-1.0f32, 1.0] {
            for sz in [-1.0f32, 1.0] {
                let n = Vec3::new(sx, sy, sz).normalize();
                let y = (q * n).y;
                if y < low {
                    low = y;
                    best = n;
                }
            }
        }
    }
    best
}

/// Obrót `q` poprawiony najkrótszą drogą tak, by ścianka `down_face(q)` leżała płasko.
pub fn flatten(q: Quat) -> Quat {
    let n = q * down_face(q);
    Quat::from_rotation_arc(n, Vec3::NEG_Y) * q
}

/// Symulacja rzutu: kości `dice` (ruchome) i `fixed` (leżące, nieruchome środki). Zwraca tor
/// każdej ruchomej kości; wszystkie tory mają tę samą długość (do uspokojenia ostatniej).
pub fn simulate(dice: &[Launch], fixed: &[Vec3]) -> Vec<Track> {
    let dt = 1.0 / (FPS * SUBSTEPS as f32);
    let mut bodies: Vec<Body> = dice
        .iter()
        .map(|l| Body {
            p: l.pos,
            v: l.vel,
            q: l.rot,
            w: l.spin,
            age: -l.delay,
            still: 0.0,
            frozen: false,
            on_floor: false,
            impact: 0.0,
        })
        .collect();
    let mut tracks: Vec<Track> = dice
        .iter()
        .map(|l| Track {
            launch: l.delay,
            ..Track::default()
        })
        .collect();
    let record = |tracks: &mut Vec<Track>, bodies: &mut [Body]| {
        for (t, b) in tracks.iter_mut().zip(bodies) {
            t.frames.push((b.p, b.q));
            let speed = std::mem::take(&mut b.impact);
            if speed >= 140.0 {
                t.impacts.push(Impact {
                    time: t.duration(),
                    speed,
                });
            }
        }
    };
    record(&mut tracks, &mut bodies);
    let max_frames = (MAX_SECONDS * FPS) as usize;
    for _ in 0..max_frames {
        for _ in 0..SUBSTEPS {
            step(&mut bodies, fixed, dt);
        }
        record(&mut tracks, &mut bodies);
        if bodies.iter().all(|b| b.frozen) {
            break;
        }
    }
    // Dojście do dokładnego leżenia na ściance (u uspokojonych kości ledwo widoczne).
    let blend = (SETTLE_BLEND * FPS).ceil() as usize;
    let ends: Vec<(Vec3, Quat, Vec3, Quat)> = bodies
        .iter()
        .map(|b| {
            let q = flatten(b.q);
            let p = Vec3::new(
                b.p.x
                    .clamp(-HALF_W + DIE_GAP_RADIUS, HALF_W - DIE_GAP_RADIUS),
                rest_height(),
                b.p.z
                    .clamp(-HALF_D + DIE_GAP_RADIUS, HALF_D - DIE_GAP_RADIUS),
            );
            (b.p, b.q, p, q)
        })
        .collect();
    for k in 1..=blend {
        let s = k as f32 / blend as f32;
        let s = s * s * (3.0 - 2.0 * s);
        for (t, (p0, q0, p1, q1)) in tracks.iter_mut().zip(&ends) {
            t.frames.push((p0.lerp(*p1, s), q0.slerp(*q1, s)));
        }
    }
    tracks
}

fn step(bodies: &mut [Body], fixed: &[Vec3], dt: f32) {
    let h0 = rest_height();
    for b in bodies.iter_mut() {
        b.age += dt;
        if b.age < 0.0 || b.frozen {
            continue;
        }
        b.v.y -= GRAVITY * dt;
        b.p += b.v * dt;
        if b.p.y > MAX_HEIGHT {
            b.p.y = MAX_HEIGHT;
            if b.v.y > 0.0 {
                b.v.y = -b.v.y * 0.7;
            }
        }
        let wl = b.w.length();
        if wl > 1e-6 {
            b.q = (Quat::from_axis_angle(b.w / wl, wl * dt) * b.q).normalize();
        }
        // Styki wierzchołków z wyściółką i rantami (dwa przejścia).
        b.on_floor = false;
        for _ in 0..2 {
            for v in VERTS {
                let r = b.q * (v * SIM_RADIUS);
                let x = b.p + r;
                if x.y < 0.0 {
                    contact(b, r, Vec3::Y, -x.y, RESTITUTION_FLOOR, FRICTION);
                    b.on_floor = true;
                }
                for (over, n) in [
                    (x.x - HALF_W, Vec3::NEG_X),
                    (-HALF_W - x.x, Vec3::X),
                    (x.z - HALF_D, Vec3::NEG_Z),
                    (-HALF_D - x.z, Vec3::Z),
                ] {
                    if over > 0.0 {
                        contact(
                            b,
                            b.q * (v * SIM_RADIUS),
                            n,
                            over,
                            RESTITUTION_WALL,
                            WALL_FRICTION,
                        );
                    }
                }
            }
        }
        // Wygaszanie przy wyściółce i coraz mocniejsze po `SOFT_AFTER`.
        let soft = ((b.age - SOFT_AFTER) / (MAX_SECONDS - SOFT_AFTER)).clamp(0.0, 1.0);
        let damp = if b.on_floor { CONTACT_DAMPING } else { 0.0 } + SOFT_DAMPING * soft * soft;
        let k = (1.0 - damp * dt).max(0.0);
        b.w *= k;
        if b.on_floor {
            b.w.y *= (1.0 - TWIST_DAMPING * dt).max(0.0);
        }
        if b.on_floor && soft > 0.0 {
            b.v.x *= k;
            b.v.z *= k;
        }
    }
    // Kości ze sobą: pionowe walce (wypchnięcie w poziomie, odbicie prędkości).
    let r2 = 2.0 * DIE_GAP_RADIUS;
    for i in 0..bodies.len() {
        if bodies[i].age < 0.0 {
            continue;
        }
        for j in i + 1..bodies.len() {
            if bodies[j].age < 0.0 {
                continue;
            }
            let (a, b) = bodies.split_at_mut(j);
            let (a, b) = (&mut a[i], &mut b[0]);
            // Na różnych wysokościach (jedna jeszcze w powietrzu nad drugą) się mijają.
            if (a.p.y - b.p.y).abs() > 2.0 * SIM_RADIUS {
                continue;
            }
            let d = Vec3::new(b.p.x - a.p.x, 0.0, b.p.z - a.p.z);
            let dist = d.length();
            if dist >= r2 {
                continue;
            }
            let n = if dist > 1e-3 { d / dist } else { Vec3::X };
            let pen = r2 - dist;
            let (wa, wb) = match (a.frozen, b.frozen) {
                (true, true) => continue,
                (true, false) => (0.0, 1.0),
                (false, true) => (1.0, 0.0),
                (false, false) => (0.5, 0.5),
            };
            a.p -= n * pen * wa;
            b.p += n * pen * wb;
            let rel = (b.v - a.v).dot(n);
            if rel < 0.0 {
                // Jedno uderzenie pary, także gdy jedna z kości już leży.
                a.impact = a.impact.max(-rel);
                let j = -(1.0 + RESTITUTION_DICE) * rel / (wa + wb).max(1e-6);
                a.v -= n * j * wa;
                b.v += n * j * wb;
                // Zderzenie podkręca obie kości wokół osi pionowej.
                a.w.y += rel * 0.01 * wa;
                b.w.y -= rel * 0.01 * wb;
            }
            if a.frozen != b.frozen {
                // Potrącona leżąca kość zostaje (nie ruszamy jej toru), więc ta w ruchu odbija.
            }
        }
        for f in fixed {
            let a = &mut bodies[i];
            let d = Vec3::new(a.p.x - f.x, 0.0, a.p.z - f.z);
            let dist = d.length();
            if dist >= r2 || (a.p.y - f.y).abs() > 2.0 * SIM_RADIUS {
                continue;
            }
            let n = if dist > 1e-3 { d / dist } else { Vec3::X };
            a.p += n * (r2 - dist);
            let vn = a.v.dot(n);
            if vn < 0.0 {
                a.impact = a.impact.max(-vn);
                a.v -= n * vn * (1.0 + RESTITUTION_DICE);
            }
        }
    }
    // Wypchnięcie przez sąsiadów nie wciska kości w rant: środek najwyżej tak blisko rantu, jak
    // kość leżąca, prędkość w stronę rantu znika.
    let (lx, lz) = (HALF_W - DIE_GAP_RADIUS, HALF_D - DIE_GAP_RADIUS);
    for b in bodies.iter_mut().filter(|b| !b.frozen && b.age >= 0.0) {
        if b.p.x.abs() > lx {
            b.p.x = b.p.x.clamp(-lx, lx);
            if b.v.x * b.p.x > 0.0 {
                b.impact = b.impact.max(b.v.x.abs());
                b.v.x = -b.v.x * RESTITUTION_WALL;
            }
        }
        if b.p.z.abs() > lz {
            b.p.z = b.p.z.clamp(-lz, lz);
            if b.v.z * b.p.z > 0.0 {
                b.impact = b.impact.max(b.v.z.abs());
                b.v.z = -b.v.z * RESTITUTION_WALL;
            }
        }
    }
    // Spoczynek: płasko na ściance, wolno, przez `REST_HOLD`, bez nachodzenia na sąsiada.
    let centres: Vec<(Vec3, bool)> = bodies.iter().map(|b| (b.p, b.age >= 0.0)).collect();
    for (i, b) in bodies.iter_mut().enumerate() {
        if b.frozen || b.age < 0.0 {
            continue;
        }
        let flat = (b.q * down_face(b.q)).y < -0.999 && (b.p.y - h0).abs() < 1.0;
        let crowded = centres.iter().enumerate().any(|(k, (c, live))| {
            *live
                && k != i
                && Vec3::new(c.x - b.p.x, 0.0, c.z - b.p.z).length() < r2 - 1.0
                && (c.y - b.p.y).abs() < 2.0 * SIM_RADIUS
        }) || fixed
            .iter()
            .any(|c| Vec3::new(c.x - b.p.x, 0.0, c.z - b.p.z).length() < r2 - 1.0);
        if flat && !crowded && b.v.length() < REST_SPEED && b.w.length() < REST_SPIN {
            b.still += dt;
            if b.still >= REST_HOLD {
                b.frozen = true;
                b.v = Vec3::ZERO;
                b.w = Vec3::ZERO;
            }
        } else {
            b.still = 0.0;
        }
    }
}

/// 24 obroty własne ośmiościanu (macierze permutacji osi ze znakami, wyznacznik +1).
pub fn symmetries() -> Vec<Quat> {
    let perms = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    let mut out = Vec::with_capacity(24);
    for p in perms {
        for s in 0..8u8 {
            let sign = |k: u8| if s & (1 << k) != 0 { -1.0 } else { 1.0 };
            let mut cols = [Vec3::ZERO; 3];
            for (c, col) in cols.iter_mut().enumerate() {
                let mut v = [0.0f32; 3];
                v[p[c]] = sign(c as u8);
                *col = Vec3::from(v);
            }
            let m = Mat3::from_cols(cols[0], cols[1], cols[2]);
            if m.determinant() > 0.0 {
                out.push(Quat::from_mat3(&m));
            }
        }
    }
    out
}

/// Obroty własne bryły (trzy), które przenoszą ściankę o normalnej `from` (oktant w układzie
/// kości) na ściankę `to`.
pub fn face_turns(from: Vec3, to: Vec3) -> Vec<Quat> {
    let all: Vec<Quat> = symmetries()
        .into_iter()
        .filter(|q| (*q * from).distance(to) < 1e-3)
        .collect();
    if all.is_empty() {
        vec![Quat::from_rotation_arc(from, to)]
    } else {
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn octant(i: usize) -> Vec3 {
        Vec3::new(
            if i & 1 == 0 { 1.0 } else { -1.0 },
            if i & 2 == 0 { 1.0 } else { -1.0 },
            if i & 4 == 0 { 1.0 } else { -1.0 },
        )
        .normalize()
    }

    #[test]
    fn symmetry_group_maps_every_face_to_every_face() {
        let g = symmetries();
        assert_eq!(g.len(), 24);
        for a in 0..8 {
            for b in 0..8 {
                let turns = face_turns(octant(a), octant(b));
                assert_eq!(turns.len(), 3);
                let q = turns[2];
                assert!((q * octant(a)).distance(octant(b)) < 1e-4);
                // Obrót własny: wierzchołki bryły przechodzą na wierzchołki.
                for v in VERTS {
                    let w = q * v;
                    assert!(VERTS.iter().any(|u| u.distance(w) < 1e-4));
                }
            }
        }
    }

    #[test]
    fn every_throw_settles_flat_inside_the_tray() {
        for seed in 0..40u64 {
            for n in [1usize, 3, 5, 8, 16] {
                let mut rng = SimRng(seed * 1000 + n as u64);
                let tracks = simulate(&throw(n, &mut rng), &[]);
                for t in &tracks {
                    assert!(t.duration() <= MAX_SECONDS + SETTLE_BLEND + 0.05);
                    let (p, q) = t.end();
                    assert!((q * down_face(q)).y < -0.9999, "{seed} {n}");
                    assert!((p.y - rest_height()).abs() < 1e-3);
                    assert!(p.x.abs() < HALF_W && p.z.abs() < HALF_D, "{seed} {n} {p}");
                    // Nigdy głęboko w wyściółce ani w rancie, nigdy ponad tackę.
                    for (c, r) in &t.frames {
                        assert!(c.y <= MAX_HEIGHT + 1e-3);
                        for v in VERTS {
                            let x = *c + *r * (v * SIM_RADIUS);
                            assert!(x.y > -3.0, "{seed} {n}: {x}");
                            assert!(x.x.abs() < HALF_W + 4.0 && x.z.abs() < HALF_D + 4.0);
                        }
                    }
                }
                // Leżące kości nie wchodzą w siebie (więcej niż kilka mm).
                for (i, a) in tracks.iter().enumerate() {
                    for b in &tracks[i + 1..] {
                        let (pa, pb) = (a.end().0, b.end().0);
                        let d = Vec3::new(pa.x - pb.x, 0.0, pa.z - pb.z).length();
                        assert!(d > 2.0 * DIE_GAP_RADIUS - 6.0, "{seed} {n}: {d}");
                    }
                }
            }
        }
    }

    /// Od pierwszego dotknięcia wyściółki: przewroty przez krawędź (zmiana ścianki na dole przy
    /// wyściółce), wszystkie zmiany ścianki na dole (także w podskokach), ułamek czasu ruchu
    /// spędzony na ślizganiu płasko na ściance i czas do uspokojenia kości (s).
    fn stats(t: &Track) -> (usize, usize, f32, f32) {
        let h0 = rest_height();
        let lowest = |c: Vec3, q: Quat| {
            VERTS
                .iter()
                .map(|v| (c + q * (*v * SIM_RADIUS)).y)
                .fold(f32::MAX, f32::min)
        };
        let n = t.frames.len() - (SETTLE_BLEND * FPS).ceil() as usize;
        let first = (0..n).find(|&k| lowest(t.frames[k].0, t.frames[k].1) < 1.0);
        let Some(first) = first else {
            return (0, 0, 0.0, 0.0);
        };
        let (mut flips, mut turns, mut slide, mut moving, mut last_move) = (0, 0, 0, 0, first);
        let mut face = down_face(t.frames[first].1);
        for k in first + 1..n {
            let (c0, q0) = t.frames[k - 1];
            let (c, q) = t.frames[k];
            let speed = Vec3::new(c.x - c0.x, 0.0, c.z - c0.z).length() * FPS;
            let spin = q.angle_between(q0) * FPS;
            if speed < 15.0 && spin < 0.6 {
                continue;
            }
            last_move = k;
            moving += 1;
            let f = down_face(q);
            if f != face {
                turns += 1;
                if lowest(c, q) < 3.0 {
                    flips += 1;
                }
            }
            face = f;
            let flat = (q * f).y < -0.995 && c.y < h0 + 1.0;
            if flat && speed > 20.0 && spin < 2.0 {
                slide += 1;
            }
        }
        (
            flips,
            turns,
            slide as f32 / moving.max(1) as f32,
            last_move as f32 / FPS,
        )
    }

    #[test]
    fn dice_tumble_rather_than_slide() {
        let (mut flips, mut turns, mut slide, mut dice) = (0usize, 0usize, 0.0f32, 0usize);
        let mut times = Vec::new();
        let mut active = Vec::new();
        for seed in 0..60u64 {
            let n = 1 + (seed % 8) as usize;
            let tracks = simulate(&throw(n, &mut SimRng(seed)), &[]);
            times.push(tracks[0].duration());
            for t in &tracks {
                let (f, u, s, end) = stats(t);
                active.push(end);
                flips += f;
                turns += u;
                slide += s;
                dice += 1;
            }
        }
        times.sort_by(f32::total_cmp);
        active.sort_by(f32::total_cmp);
        eprintln!(
            "ruch widoczny do: min {:.2} med {:.2} max {:.2} s",
            active[0],
            active[active.len() / 2],
            active[active.len() - 1]
        );
        let (mf, mt, ms) = (
            flips as f32 / dice as f32,
            turns as f32 / dice as f32,
            slide / dice as f32,
        );
        eprintln!(
            "przewroty przy wyściółce/kość {mf:.2}, zmiany ścianki/kość {mt:.2}, ślizg {:.1}%,              rzut min {:.2} med {:.2} max {:.2} s",
            ms * 100.0,
            times[0],
            times[times.len() / 2],
            times[times.len() - 1]
        );
        assert!(mf >= 3.0, "{mf}");
        assert!(mt >= 5.0, "{mt}");
        assert!(ms < 0.2, "{ms}");
    }

    /// Czas rzutu: mediana 1,3-2,0 s, najdłużej do `MAX_SECONDS` (z dojściem do leżenia).
    #[test]
    fn throw_time_is_close_to_a_second() {
        let mut d: Vec<f32> = (0..120u64)
            .map(|seed| {
                let n = 1 + (seed % 8) as usize;
                simulate(&throw(n, &mut SimRng(seed)), &[])[0].duration()
            })
            .collect();
        d.sort_by(f32::total_cmp);
        let med = d[d.len() / 2];
        eprintln!(
            "rzut: min {:.2} s, mediana {med:.2} s, max {:.2} s",
            d[0],
            d[d.len() - 1]
        );
        assert!((1.3..=2.0).contains(&med), "{med}");
        assert!(d[d.len() - 1] <= MAX_SECONDS + SETTLE_BLEND + 0.05);
    }

    #[test]
    fn throws_differ_between_seeds() {
        let a = simulate(&throw(4, &mut SimRng(1)), &[]);
        let b = simulate(&throw(4, &mut SimRng(2)), &[]);
        let ends_a: Vec<Vec3> = a.iter().map(|t| t.end().0).collect();
        let ends_b: Vec<Vec3> = b.iter().map(|t| t.end().0).collect();
        assert!(
            ends_a
                .iter()
                .zip(&ends_b)
                .any(|(x, y)| x.distance(*y) > 10.0)
        );
        assert_eq!(a[0].sample(f32::MAX), a[0].end());
        assert_eq!(a[0].sample(-1.0), a[0].frames[0]);
        // Ten sam rzut z tym samym ziarnem jest powtarzalny (zrzuty ekranu).
        let c = simulate(&throw(4, &mut SimRng(1)), &[]);
        assert_eq!(a[0].frames.len(), c[0].frames.len());
        assert_eq!(a[0].end(), c[0].end());
    }

    #[test]
    fn impacts_follow_flight_and_contacts_without_resting_noise() {
        let drop = Launch {
            pos: Vec3::Y * 40.,
            vel: Vec3::ZERO,
            rot: Quat::IDENTITY,
            spin: Vec3::ZERO,
            delay: 0.10,
        };
        let tracks = simulate(&[drop], &[]);
        let first = tracks[0].impacts[0];
        let fall = (2. * (drop.pos.y - SIM_RADIUS) / GRAVITY).sqrt();
        assert!((first.time - drop.delay - fall).abs() <= 1. / FPS);
        assert!(first.speed > 300.);

        let collide = |sign: f32| Launch {
            pos: Vec3::new(20. * sign, 35., 0.),
            vel: Vec3::X * (-300. * sign),
            delay: 0.,
            ..drop
        };
        let tracks = simulate(&[collide(1.), collide(-1.)], &[]);
        let hits: Vec<_> = tracks
            .iter()
            .flat_map(|t| &t.impacts)
            .filter(|hit| hit.time < 0.05)
            .collect();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].speed, 600.);

        let still = Launch {
            pos: Vec3::Y * rest_height(),
            rot: flatten(drop.rot),
            ..drop
        };
        assert!(simulate(&[still], &[])[0].impacts.is_empty());
    }

    #[test]
    fn rethrow_avoids_lying_dice() {
        let lying = [Vec3::new(0.0, rest_height(), 0.0)];
        let mut rng = SimRng(5);
        let from = [Vec3::new(35.0, rest_height(), 10.0)];
        let t = simulate(&rethrow(&from, &mut rng), &lying);
        let (p, _) = t[0].end();
        let d = Vec3::new(p.x, 0.0, p.z).length();
        assert!(d > 2.0 * DIE_GAP_RADIUS - 6.0, "{p}");
    }
}
