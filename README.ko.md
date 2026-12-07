# Tametsume

**글로 쓴 키포즈를 재패니메이션식 액션 모션으로 컴파일한다.** 코딩 에이전트나 사람이 공격 동작을 쓰고,
문제를 확인하고, 고치는 한 바퀴가 1초 안에 끝나도록 만들었다. 에디터, 게임 엔진, GPU가 필요 없다.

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
- `[weapon]`: `sword`, `dual`, `hammer`, `staff`, `pistol`.
- 한 파일이 키가 다른 캐릭터에 맞춰진다. 연속기는 `after` / `cancel`, 회전은 `spin`.
- Godot 4와 VRoid(`J_Bip_*`) 골격: `godot/tametsume_clip.gd`로 직접 구동하거나 `godot/tametsume_bake.gd`로 Animation을 굽는다.

필드 전체와 파일 형식은 [README.md](README.md)와 [spec.rs](crates/tametsume/src/spec.rs), 계획은 [ROADMAP.md](ROADMAP.md).
