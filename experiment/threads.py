# Experiment: the threads of a `debuggerd -b` report that have frames of the
# core library, with the frames that say something.
import re, sys
text = open(sys.argv[1], errors='replace').read()
print(len(text.splitlines()), 'lines')
for block in re.split(r'\n(?=")', text):
    lines = block.splitlines()
    if not lines or not lines[0].startswith('"'):
        continue
    frames = [l.strip() for l in lines[1:] if l.strip().startswith('#')]
    core = [f for f in frames if 'usir' in f]
    if not core:
        continue
    print(lines[0][:60])
    for f in frames[:14]:
        print('   ', re.sub(r'\s+', ' ', f)[:150])
