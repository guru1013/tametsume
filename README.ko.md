# Tametsume

**동작을 말과 수치로 묘사하면 게임에 바로 쓰는 애니메 액션 클립이 나온다.** AI 에이전트가 몸이
하는 일, 즉 얼마나 낮게 앉는지, 몸통을 몇 도 숙이고 비트는지, 어느 발을 몇 m 내딛는지, 타격이 어디에
닿는지를 적으면, 타메츠메가 맞춰질 캐릭터 몸에서 모든 관절을 계산하고, 애니메 타이밍을 입히고, 사람과
전문 모캡에서 잰 기준으로 검사한 뒤, 에이전트가 그대로 받아 적을 수 있는 한 줄로 고칠 점을 알려 준다.
한 바퀴가 1초쯤이고 에디터, 게임 엔진, GPU가 필요 없다. 캐릭터와 그 몸에 입히고 들리는 부품도 같은
방식의 도구로 만든다.

에이전트에게 [AGENTS.md](AGENTS.md)를 읽히고 원하는 동작을 말하면 된다.

타메(溜め)와 츠메(詰め)는 작화 용어로, 예비 동작을 머금는 것과 순식간에 몰아치는 것을 말한다.

![글로 쓴 여섯 동작: 찌르기, 띄우기, 옆돌기, 뒤차기, 회전베기, 장풍](docs/gallery.gif)

### 자세는 묘사로 쓴다

위 찌르기의 타격 자세(`motions/anime/study/thrust.toml`에서 몇 줄 생략):

```toml
[poses.impact]
from = "stance"
crouch = 0.42                                # 다리 길이의 42%만큼 앉기
face = 16                                    # 골반을 정면에서 16도 돌리기
lean = [50, -8]                              # 몸통 앞으로 50도, 왼쪽으로 8도
twist = -10                                  # 가슴을 골반 대비 비틀기
step = { foot = "left", forward = 0.62 }     # 앞발을 0.62m 내딛기
reach = { hand = "right", toward = [0, 0.35, 1], extend = 1.0 }   # 칼 든 팔을 끝까지 뻗기
left_fingers = "fist"
```

상대가 있으면 `target = [오른쪽, 위, 앞]`을 한 번 적고 타격 키에 `at = "target"`을 두면, 칼끝·주먹·발끝이
그 자리에 닿도록 도구가 맞춘다. 숫자가 더 분명한 곳은 `hips`, `chest_turn`, `right_hand` 같은 좌표를
같은 자세에 섞어 쓴다.

### 돌려받는 것

빌드마다 측정값과 문제를 담은 JSON 한 줄과 눈으로 볼 검수 시트가 나온다. 자세 하나만 고치면 풀리는
문제에는 도구가 사본에 미리 시험해 본 수정이 붙는다:

```
missed_target | the blow lands 42 cm short of `at` ...
try           | clears `missed_target` (...): write `hips = [0.06, -0.1, 0.36]` and `left_foot = [-0.04, 0.1, 0.52]` in `[poses.impact]`
```

- **애니메 타이밍**: 키포즈에 머물렀다 몇 프레임에 몰아치기, 빠른 프레임의 팔·칼 늘이기, 타격 순간의
  찌그러짐, 지나쳤다 자리 잡는 스프링 몸, 척추의 C자·역C자, 스미어·카메라 흔들림·섬광·히트스톱 데이터.
- **동작에 맞는 검사**: 찌르기·패리·옆돌기를 각각 다른 기준으로 판정하고, 기준마다 근거(검도 영상, 골프·야구
  연구, CC0 모캡)가 붙어 있다. 드라이런으로 정상 모션에 결함을 심어 검사가 잡는지 증명한다.
- **게임용 출력**: 타격·캔슬·히트스톱·이벤트가 담긴 `clip.json`, VRM 1.0용 `.vrma`, 재생·굽기·흔들림·스미어용
  Godot 4 스크립트, 셸 없는 에이전트를 위한 MCP 서버.

## 실행

```
cargo run --release -- motions/katana/slash_a.toml
cargo run --release -- motions/katana/slash_a.toml motions/katana/slash_b.toml motions/katana/finisher.toml --video --combo
```

`out/`에 게임용 `<name>.clip.json`과 검수용 `<name>.sheet.png`를 쓰고, 측정값과 문제를 JSON 한 줄로 출력한다. 검수 시트는 마네킹이라, 포즈가 실제 캐릭터에서 어떻게 읽히는지는 `tametsume film my_move.toml --model 캐릭터.glb`로 본다. Blender가 모델의 재질과 칼까지 그려 3/4 시점과 게임 카메라에서 렌더한다(`out/<name>.film.png`).
종료 코드 0 정상, 1 무기가 몸을 관통, 2 입력 오류. `--video`는 ffmpeg가 필요하다.

BVH 모션캡처도 같은 방식으로 판정한다: `tametsume capture.bvh`는 관절을 이름으로 맞춰 이 골격에 옮기고(각 뼈의 회전은 관절 위치에서 구하고 60fps로 리샘플), `out/<name>.clip.json`을 쓴 뒤 판정한다. 베기·펀치·킥으로 보려면 `--kind`를 준다.

끝난 클립이나 캡처는 편집할 모션 파일로 되돌릴 수 있다: `tametsume keys capture.bvh`(또는 `clip.json`)는 키 사이를 직선으로 그렸을 때 몸이 2cm 넘게 벗어나는 곳마다 키를 둔다(`--within cm`, 또는 `--every 프레임`). 그래서 키가 애니메이터가 잡을 극점에 놓이고, 포즈마다 저자가 쓰는 필드로 풀어 쓴다. 히트를 표시하고, 포즈를 더 밀고, `tsume`을 더해 컴파일하면 캡처의 타이밍과 체중 이동이 남은 초안이 된다. 손대지 않고 다시 컴파일하면 손발이 몇 cm 안에 머문다. `--strike right_hand --range a:b`는 첫 단계를 대신한다: 가장 빠른 타격을 찾아 히트로 키를 잡고 그 앞의 모은 자세를 잡아 두어, 캡처의 타격이 멈춘 자세에서 터져 나온다. 무기를 든 클립은 `[weapon]`과 키마다 `blade`·`grip`·두 손 잡기를 함께 쓰고, 원래 몸의 골반 높이(`authored_hips`)를 적어 다른 `--skeleton`에도 맞춰진다.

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
- 자세를 좌표 대신 동작 묘사와 수치로 적을 수 있다: `crouch`(다리 길이 대비 앉는 비율), `face`(골반이 향하는 각도), `lean`(몸통 기울기), `twist`(가슴 비틀기), `stance`(두 발 간격·앞뒤 거리·앞발), `step`(한 발을 앞·옆으로 몇 m), `weight_on`(발은 붙인 채 체중을 어느 발에 몇 % 싣기: 골반이 그 발 위로 가고 반대쪽 엉덩이가 내려가며 어깨가 반대로 기운다), `reach`(손을 어느 방향으로 팔 길이의 몇 %). `look`(시선)도 있고, 방향은 `right_elbow = "out_down"`처럼 이름으로 쓸 수 있다. 상대가 있는 동작은 맨 위에 `target = [오른쪽, 위, 앞]`을 한 번 적고 `reach`·`look`·타격 키의 `at`을 `"target"`으로 두면 상대 위치 한 줄만 바꿔 동작 전체를 다시 겨눈다. 도구가 맞춰지는 몸에서 골반·회전·발·손 위치를 계산한다.
- 타격 키에 `at = [오른쪽, 위, 앞]`(세상 좌표)을 적으면 칼끝·주먹·발끝이 그 자리에 맞도록 도구가 칼 방향과 손·발 위치를 맞춘다. 닿지 않는 자리면 자세를 그대로 두고 `missed_target`으로 얼마나 모자란지 알린다.
- 자세 하나만 고치면 풀리는 경고(팔꿈치 튐, 손목 꺾임, 칼이 몸에 닿음 등)에는 `try` 힌트가 붙는다: 도구가 사본에 미리 적용해서 그 경고를 없애고 새 경고도 만들지 않은 한 줄(팔꿈치 방향·`blade` 회전·손 이동)과 적을 자세.
- `hang = "left"`: 팔을 힘 빼고 늘어뜨린다. 몸통이 기울어도 어깨에서 중력 방향으로 떨어지고, 팔꿈치는 살짝 굽고 손가락은 풀린다(`motions/anime/study/loose_idle.toml`).
- 상체를 숙인(`lean`) `crouch`는 무게 중심이 발 위에 오도록 골반이 스스로 뒤로 빠진다. 깊이 웅크린 준비 동작이 무너지지 않고 웅크린 용수철처럼 읽힌다(`motions/hammer/jump_smash.toml`).
- 손에 쥐지 않고 손 옆에 떠 있는 무기(마도서, 오브)는 `[weapon] floats`: 손은 자유롭게 펴고 손목을 꺾을 수 있고(`right_fingers`, `right_wrist`), clip.json `floats`가 프레임마다 무기 위치를 준다. 검수 시트는 손바닥에 어두운 점을 찍어 손바닥과 손등을 구분한다.
- `[[contacts]]`: 몸이 그 위로 돌아가는 동안 손·발이 세상의 한 지점을 짚는다(`part`, `at`, `from`, `to`). `spin`·`flip`·`tumble`을 거꾸로 돌려 매 프레임 그 자리에 두므로 키는 몸만 잡으면 된다. 옆돌기는 키 13개와 접점 6개.
- Godot 4와 VRoid(`J_Bip_*`) 골격: `godot/tametsume_clip.gd`로 직접 구동하거나 `godot/tametsume_bake.gd`로 Animation을 굽는다.
- Godot은 glTF 애니메이션을 기본 30fps로 가져와 60fps로 구운 `.glb` 클립의 프레임을 하나 걸러 버린다(두 프레임에 지나가야 할 동작이 네 프레임에 번지고 디딘 발이 미끄러짐). Import 독에서 `animation/fps`를 60으로, 또는 `project.godot`의 `[importer_defaults]`에 `scene={"animation/fps": 60}`.
- 보고서가 보지 않은 것과 게임식 재생: 모든 보고서의 `coverage`는 꺼진 검사(종류 프로필인지 모션의 `[checks]`인지, 이유는 `[checks.basis] off = "..."`), 일부 구간에서만 돈 검사(공중 프레임, 부유, 루프), 클립 하나로는 볼 수 없는 것(전환, 일부 구간 반복, 내보내기·가져오기, 스키닝된 표면)을 적는다. `tametsume play idle.toml --loop 0.3:0.75 --for 2.4`는 게임처럼 재생한다: 가진 구간(`--range`), 반복 구간, 상태 유지 시간, 배속(`--rate`), 루트 수평 이동 제거(`--in-place`)를 틱마다 돌려, 되감는 틱에서 부위가 자기 최대 걸음보다 크게 뛰면 `play_seam`을 내고 그 앞뒤 틱을 그린다. `tametsume compare 원본.clip.json 기록.clip.json`은 두 클립을 한 시계에 놓고 머리·손·발 궤적을 골반 기준으로 대조한다(`trace`): 반대로 움직이면 `path_reversed`, 5 cm 넘게 벗어나면 `path_off`. 키가 줄어도 궤적이 같으면 경고하지 않는다.
- 게임의 투시 패스 판정: `godot/tametsume_xray.gd`가 한 틱, 게임 카메라에서 투시 패스를 켠 화면과 끈 화면, 부위(몸·옷·소품·외곽선)를 단색으로 칠한 ID 화면을 벽 없이, 그리고 거리별 벽을 두고 찍는다. `tametsume xray probe.json`은 색이 아니라 켜고 끈 차이로 패스의 픽셀을 찾아 `xray_without_wall`(가린 것이 없는데 투시), `xray_gap`(벽 뒤 부위 누락), `xray_excess`(윤곽 밖으로 번짐), `xray_probe_failed`(벽 뒤에 패스가 전혀 없음: 패스가 꺼졌거나 벽이 없음)를 내고 `<probe>.xray.png`(초록: 부위 위 투시, 빨강: 벽 뒤 누락, 자홍: 빈 곳)를 그린다. 의도적으로 뺀 부위는 `excluded`, 혼합 픽셀은 따로(`faint_px`), 뼈와 스킨의 틱이 다른 촬영은 보류한다. 효과 나이(`rec.age`)는 `record.effects`에 남고, 게임이 도는데 나이가 멈추면 `effect_stale`.
- 게임이 그린 얼굴 판정: `godot/tametsume_face.gd`가 표정마다 머리뼈에 고정한 각도(0·28·−42·72·±90 등)에서 실제 렌더와 재질 이름별 부위 ID 화면(피부·흰자·홍채·눈썹·입·치아·머리카락)을 머리카락을 보인 컷과 숨긴 컷으로 찍는다. `tametsume face face.json`은 부위 경계를 렌더 위에 겹치고(`<probe>.face.png`), 부위별 픽셀과 가장 큰 고휘도 덩어리, 눈썹 조각, 측면 옆선(눈썹·미간·코끝·입술·턱끝)을 주며 `eye_open_when_closed`(감은 눈에 흰자), `teeth_leak`(입 밖 치아), `face_hole`(얼굴에 뚫린 배경), 힌트 `brow_broken`(머리카락이 아닌 피부로 끊긴 눈썹)을 낸다. 윙크·앞머리로 가린 눈은 `covered`. 옆선 수치는 원화 비교용이다.
- 게임이 실제로 보여 준 것 판정: `godot/tametsume_record.gd`가 매 틱 화면의 자세(블렌드·스프링·IK 이후), 요청한 클립과 그린 클립, 노드의 위치와 회전, 게임 이벤트, 스키닝된 신발 최저점을 `record`가 붙은 clip.json으로 기록한다. `tametsume record.clip.json`은 기록된 골격 위에서 게임이 옮긴 자리 그대로 모든 검사를 하고, `name_clash`(한 이름이 두 파일에서 재생됨), `sole_in_floor`·`sole_slide`(게임이 스키닝한 신발), 경고마다 그때 화면의 클립·시각·직전 클립과의 간격·요청했지만 그려지지 않은 것(`record.at_issues`), 판정하지 못한 것(`unchecked`)을 덧붙인다. 쥔 소품(`rec.prop(node)`, 축은 소품 메시에서 잼)과 손마다의 의도(`rec.hold("left", 0.08)`, `rec.release("left")`)를 주면 그려진 소품에 대해 손별 상태를 틱마다 따라가고(`record.hands`: free·approach·hold·off·touch와 거리), `hand_off_prop`(쥐어야 할 손이 손잡이를 떠남), `late_regrip`(허용 시간보다 늦게 다시 잡음), 힌트 `open_grip`(손잡이 위에서 손가락이 펴짐)을 낸다. `hold`가 없으면 거리만 보고하고 판정하지 않는다. 그 밖에 움직이는 것(이펙트·방패·마도서, `rec.node("shield", node)`)과 얼굴 블렌드 셰이프(`rec.face(mesh)`)도 기록한다: `record.nodes`·`record.face`는 각각 한 틱 최대 변화를, `record.at_issues`는 경고 순간의 위치(골반 기준)와 켜진 표정을 준다. 인도·계단처럼 지면 높이가 다르면 틱마다 `rec.ground(높이)`로 알려 주면 밑창·지지발·발 검사가 그 지면 기준으로 판정된다(점프 중 몸 높이는 지면으로 보지 않음). `record.contacts`는 발마다 모든 지지 구간(틱, 뒤꿈치↔앞꿈치 최저점 교체 횟수, 같은 점의 이동, 발끝 이동, 몸 이동·회전, 피벗 여부)을 주고, `sole_slide`는 구간마다 따로 경고한다. `out/<clip>.timeline.png`는 기록을 한 시간축에 펼친다: 입력, 그려진 클립과 그 안의 시각, 이벤트별 줄(`HIT`·`STOP`은 곡선까지 세로선), 정지 안팎의 멈춘 구간(한 틱 3 mm 미만), 골반·가슴·머리·양손 속도와 최고점(`record.timeline`). `rec.ghost`로 지정한 잔상은 각자 보여 주는 클립 시각에 본체가 같은 시각을 보인 틱과 대조한다(`record.ghosts`: 지연 틱, 손·소품 거리, 힌트 `ghost_off`). 순간이동은 그 틱에 `event("teleport")`를 보내면 이후 기록 전체(루트·밑창·소품·노드·머리 다발·카메라)를 직전 구간에 이어 붙여, 점프를 미끄러짐이나 휘두르기로 보지 않고 몸 자체의 자세는 그대로 판정한다(`record.teleports`, 표시 없는 1 m 넘는 점프는 힌트 `teleport_unmarked`). 플레이어 카메라(`rec.camera`)를 주면 `record.camera`가 틱마다 화면 안 관절 비율, 카메라 전환, 몸의 순간 이동을 기록하고, 카메라가 인물을 놓치면 `off_camera`(의도한 퇴장은 `offscreen` 이벤트), 몸만 옮겨지고 지정한 노드가 남으면 `prop_left_behind`(의도면 `detach:<이름>`)를 낸다. `rec.strand("side_l", [뼈...], "left")`로 지정한 머리 다발은 스프링 뒤 체인으로 기록되고, 머리 기준 좌표에서 각 다발의 정지 형태와 비교해 판정한다: `strand_fold`(정지 때 없던 꺾임), `strand_stretch`(마디 늘어남), 힌트 `strands_swap`(이웃 다발 끝이 정지 때와 반대편), 검사한 다발 수와 누락된 뼈, 최악 순간 앞뒤 틱을 뒤·옆에서 그린 `<clip>.strands.png`. 처음부터 휜 끝은 접힘이 아니다. 거리 수치는 비교용이고 경고 한계가 아니다.

필드 전체와 파일 형식은 [README.md](README.md)와 [spec.rs](crates/tametsume/src/spec.rs), 계획은 [ROADMAP.md](ROADMAP.md).

## 모션 종류별 경고, 드라이런, 캐릭터와 부품

- `kind = "parry"`(또는 `--kind`)처럼 모션 종류를 적으면 그 종류에 맞는 경고 기준으로 판정한다. 종류마다 [profiles](crates/tametsume/profiles)에 근거가 붙은 기준이 있고, 손목 기준은 휘두르기 단계(모으기·휘두르기·타격·팔로스루·가드)마다 다르다. 게임별로는 `--profile`로 덮어쓴다.
- 칼날은 타격 순간만이 아니라 베는 모든 프레임에서 판정한다. `edge_trails`는 휘두르기나 팔로스루에서 칼 옆면이나 등이 앞서면 경고하고 원인(왔던 길로 되돌아가는 팔로스루, 날이 돌기 전에 터지는 휘두르기)을 말해 준다. `grip_inverted`는 무기를 거꾸로 쥔 것을 잡고, 진짜 역수 파지는 `[weapon] reversed = true`, 칼을 든 달리기는 `carry` 종류로 판정한다.
- `[feel] track = 1`은 모션을 가벼운 물리 몸에 통과시킨다. 타격 뒤 상체가 늦게 따라와 자리 잡고 무릎이 받아내며, 손·칼·타격 프레임은 적은 그대로 둔다.
- `tametsume dryrun`은 정상 모션에 알려진 결함을 심어 어떤 검사가 잡는지 보여 준다. 놓치는 검사와 정상 모션에 거짓 경고를 내는 검사를 찾는 데 쓴다.
- `tametsume-character`는 성인 애니 캐릭터를 만들거나 기존 VRoid 모델(`[base]`)의 색·의상·얼굴(속눈썹, 홍채 테두리, 하이라이트, 눈썹, 입)을 바꾼다.
- `tametsume-parts`는 머리카락·옷·신발·장신구·무기를 만들고 `assemble`로 캐릭터에 입혀 모델 하나로 쓴다. 기본 출력은 `.glb`다: 표준 휴머노이드 밖의 보조 뼈(팔을 들어도 어깨 볼륨을 지키는 삼각근, 팔을 따라 미끄러지는 견갑골, 비튼 팔의 피부를 관절 한 곳에서 쥐어짜지 않고 팔 길이를 따라 나눠 주는 비틀림 뼈, 무릎을 높이 들어도 사타구니를 둥글게 지키는 고관절 뼈)를 담고, `--clip`마다 모든 뼈의 움직임을 glTF 애니메이션으로 구워 넣어 게임은 재생만 하면 된다. 옆의 `.vrm`은 보조 뼈를 뺀 VRM 도구용 사본이다. `--clip 모션.clip.json --video`를 주면 그 모션을 캐릭터에 입힌 mp4도 쓴다(클립은 먼저 `--skeleton`에 그 캐릭터 VRM을 주고 컴파일).
- 토큰 절약: `--brief`는 오류·경고만 전문으로, 힌트는 코드별 개수로, 수치 몇 개와 파일 경로만 출력한다(전체 보고서는 `<이름>.report.json`, 문제없는 모션에서 전체의 약 7분의 1). MCP `compile`은 이것이 기본이다. `--fix`는 도구가 사본에서 시험해 통과한 수정안을 모션 파일의 해당 줄에만 써 넣고 다시 컴파일한다(최대 4회, `applied`에 기록).
- 앞머리를 애니메이션 게임처럼 눈 위로 내릴 수 있다: 머리 파일의 `[eyes] over_hair = 0.05`는 눈과 눈썹을 5cm 안쪽 앞에 있는 머리카락 위로 그리는 면으로 한 번 더 넣고(재질의 `extras.over_hair`, `render_queue`로 게임에도 같은 처리를 알림), 머리카락 파일의 `bangs.over_eyes = true`는 `eyes_covered`를 60%를 넘을 때만 경고로 낸다.
- `tametsume-parts 머리.toml --settle`은 파일을 "이런 머리카락"이라는 의도로 받아, 경고가 지목한 값만 범위 안에서 경고가 사라질 만큼만 움직인다(한 걸음 넘겼다가 적은 값 쪽으로 되돌림). 보고서의 `settled`에 움직인 값, 전후 경고 코드, 파일에 되써 넣을 표(`write`)가 있다(현재 머리카락만).
- 몸은 프리셋 이름으로 주거나, 프리셋 위에 의도를 적는다: `body = { base = "standard", legs = 0.54 }`는 가랑이를 키의 그 비율(0.42~0.6)에 두고, 나머지(몸통 단면 높이, 뼈대의 엉덩이·무릎 관절)는 도구가 계산하며 목·머리·키는 그대로 둔다. 보고서의 `rest.crotch_over_height`는 허벅지가 닿아 갈라지는 곳이 아니라 몸통이 싣는 피부에서 다리가 시작하는 곳을 잰다.
- 옷이 자세마다 맞는지: `assemble --check 모델.glb --clip 모션.clip.json --out 폴더`는 VRM 0.x 모델(VRoid 내보내기도 됨: 합쳐진 몸의 재질마다 메시 하나로 본다)을 클립으로 프레임마다 움직여, 피부나 안에 입은 옷이 겉옷 밖으로 비치는 곳(`cloth_through`)과 손이 옷 속으로 들어가는 곳(`hand_in_cloth`, 손가락별)을 찾는다. 경고마다 프레임 구간, 깊이, 앞뒤 프레임 값과 함께 `폴더/<모델>.fit.png`에 그 프레임을 네 방향에서 위치를 표시해 그린다. 보고서의 `fit`에는 층마다 기준 자세와 움직일 때의 최소 여유, 몸통 위 옷의 폭과 깊이도 있다. 옷의 안팎 순서는 이름으로 정하고, `--fit fit.toml`로 순서(`layers = ["SKIN", "Tops", "Bottoms"]`는 넣어 입은 셔츠)와 의도한 접촉(`[[allow]]`: `part`, `with = "left_hand"`, `frames`, `why`)을 적는다.
