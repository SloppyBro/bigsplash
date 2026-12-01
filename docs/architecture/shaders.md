# Shader translation (RDNA2 to DXIL)

The game ships compiled AMD RDNA2 shader code. `victory-shader` translates each program into DXIL, which the NVIDIA
driver then compiles. The corpus is about 25,700 programs. Translations are cached per program and per switch
settings that change the output.

## Where DXIL differs from the console, and what we do

| Console feature | DXIL / NVIDIA reality | Our handling |
|---|---|---|
| Raw pointers into memory | no pointers; only descriptors | memory read by address goes through a page directory: about 3 dependent loads per access (expensive in the ray walkers) |
| 64 KB shared memory (LDS) per group | 32 KB limit | programs above the limit need splitting; one effects shader (`vfx_triangleClip` 6b82bc7d) is 4 bytes over and still open |
| Wave64 programs | NVIDIA runs 32-wide | "folded" or paired execution; some programs run as local waves instead (light atlas, upstream #3896/#3871) |
| Float mode (IEEE off, DX10 clamp) | DXIL defaults differ | the container carries the mode (FLOAT_MODE 0xc0); our CPU interpreter now reads it (it assumed IEEE on and dropped a x2, which produced a false "translation bug" verdict) |
| Early depth test before the pixel shader (`DB_SHADER_CONTROL` bit 12) | must be declared per shader | honoured since play-rt11 for 3,009 of ~12,000 pixel shaders: removed the smear rectangle (hidden pixels were writing a mask) |
| Dword loads ignore the two low address bits | DXIL does not | ported (upstream #3894) |
| Loops with a fixed trip count past a stage's loop cap | | run every iteration (upstream #3844) |

## Things checked and ruled out

- **FMAC/MAC operand modifiers**: suspected for the office flicker; none of the game's 488,000 multiply-add
  instructions uses them. The ported fix changes no program.
- **FinalGather / TemporalResolve translation** (the office lighting chain): match the game on true inputs; the
  earlier mismatch came from our interpreter's float-mode bug.

## Cost of translation changes

A change in the translator changes many programs at once. The NVIDIA driver then recompiles them: heavy programs take
10-13 s each, so the first start after such a change can stall for minutes at the loading screen (one judged run hit
its time limit rebuilding ~2,000 pipelines). Every translator change therefore gets one warm-up run before a judged
run. Upstream VIctory-NVIDIA #3702 (save the pipeline library early) would reduce this.

## How we check translations

- **T1**: translate the whole corpus and validate (about 2,720 programs seen in runs validate; "0 lost").
- **T3**: replay recorded frames (golden frames) and compare pictures pixel by pixel. Blind to memory-path changes
  (a replay plays back recorded memory, it does not re-run our upload logic).
- **Interpreter and capsules**: capture one dispatch's inputs and run it on our CPU RDNA2 interpreter and on the card;
  bisect differences instruction by instruction. See [../tooling.md](../tooling.md).
