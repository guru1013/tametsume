# Tametsume

**AI 에이전트가 원하는 모션 어셋을 만들기 위한 통합 하네스.** 에이전트가 키포즈를 글로 쓰면,
재패니메이션식 액션 타이밍을 입혀 게임용 클립으로 컴파일하고, 고칠 수 있는 숫자로 문제를 알려 주고,
눈으로 볼 수 있는 검수 시트를 그린다. 한 바퀴가 1초쯤이고 에디터, 게임 엔진, GPU가 필요 없다.

에이전트에게 [AGENTS.md](AGENTS.md)를 읽히고 원하는 동작을 말하면 된다.

타메(溜め)와 츠메(詰め)는 작화 용어로, 예비 동작을 머금는 것과 순식간에 몰아치는 것을 말한다.

![카타나 3타 연속기](docs/combo.gif)

## 실행

```
cargo run --release -- motions/katana/slash_a.toml
cargo run --release -- motions/katana/slash_a.toml motions/katana/slash_b.toml motions/katana/finisher.toml --video --combo
```

`out/`에 게임용 `<name>.clip.json`과 검수용 `<name>.sheet.png`를 쓰고, 측정값과 문제를 JSON 한 줄로 출력한다.
종료 코드 0 정상, 1 무기가 몸을 관통, 2 입력 오류. `--video`는 ffmpeg가 필요하다.

## 요점

- 좌표는 캐릭터 기준 `[오른쪽, 위, 앞]`(m). 포즈는 `from`에서 바뀐 것만 적는다.
- 베기는 보통 모으기 `out` → 정지 → 타격 `in` → 팔로스루 `snap` → 잔심 → 복귀.
- `[feel]`: `weight`(0 애니메이션식, 1 관성), `punch`(과장), `drift`(정지 중 미세하게 더 들어감), `step_fps`(2·3코마).
- `[feel] slack`: 동작 의도가 없는 구간(타격 사이, 넘겨주기 전)에는 팔에 힘이 빠지고 무기를 든 손이 처진다.
- `[feel] stretch`: 빠르게 지나가는 프레임에서 팔(두 손 파지면 칼)을 길게 그린다. 검사는 늘이기 전 몸으로 하고, clip.json(`lengths`, `blade_lengths`)·.vrma·Godot 플레이어는 늘인 모양을 재생한다.
- `[feel] squash`: 타격·착지 순간 몸통이 짧아지고 무릎이 더 굽었다가 튕겨 돌아온다. `[track] bounce`: 몸 스프링의 감쇠를 줄여 멈출 자리를 지나쳤다 돌아온다.
- `[feel] arc`: 척추의 C자·역C자 휨을 검사가 허락하는 만큼 더 깊게 그린다.
- clip.json `accents`: 타격과 착지마다 카메라 흔들림, 섬광, 히트스톱 뒤 머리카락·옷자락·칼집을 튕길 속도(`parts`, 각각 매달린 자리의 속도 반영). Godot 스크립트는 히트스톱을 포함한 재생 시간으로 동작: `clip_time(played)`(자세), `shake(played)`, `flash(played)`, `secondary_held(played)`(히트스톱 동안 스프링 본 정지; `godot/tametsume_springs.gd`가 멈춘 자리에 붙잡고 끝나면 튕겨 줌), `secondary_push(played)`(부위별 밀어내기). clip.json `smears`는 `godot/tametsume_smear.gd`가 그림: 칼이 지나간 면을 칼날 중간부터 끝까지 판으로, 두 프레임에 걸쳐 흐려지며 히트스톱 동안 유지; 맨손 타격은 그 타격을 넣는 정강이·팔뚝이 무릎·팔꿈치에서 쓸고 간 면.
- `[weapon]`: `sword`, `dual`, `hammer`, `staff`, `pistol`.
- 칼은 타격 때 날이 앞서도록 손목을 돌린다. 어떤 손목으로도 안 되는 베기는 `flat_cut`으로 알려준다.
- 손목과 팔뚝은 사람의 가동 범위를 넘지 않는다. 적은 `blade` 방향을 팔이 못 만들면 무기를 돌리고, 실제 방향을 보고서에 알려준다.
- 관절은 52개(몸 22 + 손가락 30). 쇄골, 척추, 발끝은 자동이고 손은 이름으로 고른다:
  `left_fingers = "seal"` (`open`, `fist`, `claw`, `point`, `seal`, `gun` 등). 시트 맨 아래 줄이 손 확대다.
- 한 파일이 키가 다른 캐릭터에 맞춰진다. 연속기는 `after` / `cancel`, 회전은 `spin`.
- 자세를 좌표 대신 동작 묘사와 수치로 적을 수 있다: `crouch`(다리 길이 대비 앉는 비율), `face`(골반이 향하는 각도), `lean`(몸통 기울기), `twist`(가슴 비틀기), `stance`(두 발 간격·앞뒤 거리·앞발), `step`(한 발을 앞·옆으로 몇 m), `reach`(손을 어느 방향으로 팔 길이의 몇 %). `look`(시선)도 있고, 방향은 `right_elbow = "out_down"`처럼 이름으로 쓸 수 있다. 상대가 있는 동작은 맨 위에 `target = [오른쪽, 위, 앞]`을 한 번 적고 `reach`·`look`·타격 키의 `at`을 `"target"`으로 두면 상대 위치 한 줄만 바꿔 동작 전체를 다시 겨눈다. 도구가 맞춰지는 몸에서 골반·회전·발·손 위치를 계산한다.
- 타격 키에 `at = [오른쪽, 위, 앞]`(세상 좌표)을 적으면 칼끝·주먹·발끝이 그 자리에 맞도록 도구가 칼 방향과 손·발 위치를 맞춘다. 닿지 않는 자리면 자세를 그대로 두고 `missed_target`으로 얼마나 모자란지 알린다.
- 자세 하나만 고치면 풀리는 경고(팔꿈치 튐, 손목 꺾임, 칼이 몸에 닿음 등)에는 `try` 힌트가 붙는다: 도구가 사본에 미리 적용해서 그 경고를 없애고 새 경고도 만들지 않은 한 줄(팔꿈치 방향·`blade` 회전·손 이동)과 적을 자세.
- `[[contacts]]`: 몸이 그 위로 돌아가는 동안 손·발이 세상의 한 지점을 짚는다(`part`, `at`, `from`, `to`). `spin`·`flip`·`tumble`을 거꾸로 돌려 매 프레임 그 자리에 두므로 키는 몸만 잡으면 된다. 옆돌기는 키 13개와 접점 6개.
- Godot 4와 VRoid(`J_Bip_*`) 골격: `godot/tametsume_clip.gd`로 직접 구동하거나 `godot/tametsume_bake.gd`로 Animation을 굽는다.

필드 전체와 파일 형식은 [README.md](README.md)와 [spec.rs](crates/tametsume/src/spec.rs), 계획은 [ROADMAP.md](ROADMAP.md).

## 모션 종류별 경고, 드라이런, 캐릭터와 부품

- `kind = "parry"`(또는 `--kind`)처럼 모션 종류를 적으면 그 종류에 맞는 경고 기준으로 판정한다. 종류마다 [profiles](crates/tametsume/profiles)에 근거가 붙은 기준이 있고, 손목 기준은 휘두르기 단계(모으기·휘두르기·타격·팔로스루·가드)마다 다르다. 게임별로는 `--profile`로 덮어쓴다.
- 칼날은 타격 순간만이 아니라 베는 모든 프레임에서 판정한다. `edge_trails`는 휘두르기나 팔로스루에서 칼 옆면이나 등이 앞서면 경고하고 원인(왔던 길로 되돌아가는 팔로스루, 날이 돌기 전에 터지는 휘두르기)을 말해 준다. `grip_inverted`는 무기를 거꾸로 쥔 것을 잡고, 진짜 역수 파지는 `[weapon] reversed = true`, 칼을 든 달리기는 `carry` 종류로 판정한다.
- `[feel] track = 1`은 모션을 가벼운 물리 몸에 통과시킨다. 타격 뒤 상체가 늦게 따라와 자리 잡고 무릎이 받아내며, 손·칼·타격 프레임은 적은 그대로 둔다.
- `tametsume dryrun`은 정상 모션에 알려진 결함을 심어 어떤 검사가 잡는지 보여 준다. 놓치는 검사와 정상 모션에 거짓 경고를 내는 검사를 찾는 데 쓴다.
- `tametsume-character`는 성인 애니 캐릭터를 만들거나 기존 VRoid 모델(`[base]`)의 색·의상·얼굴(속눈썹, 홍채 테두리, 하이라이트, 눈썹, 입)을 바꾼다.
- `tametsume-parts`는 머리카락·옷·신발·장신구·무기를 만들고 `assemble`로 캐릭터에 입혀 VRM 하나로 쓴다.
