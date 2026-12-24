import argparse
import array
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import urllib.request
import wave

ROOT = Path(__file__).resolve().parents[1]
RATE = 48000


def pcm(path):
    raw = subprocess.check_output([
        'ffmpeg', '-v', 'error', '-i', str(path), '-ac', '1', '-ar', str(RATE),
        '-f', 'f32le', '-',
    ])
    samples = array.array('f', raw)
    if sys.byteorder != 'little':
        samples.byteswap()
    return samples


def takes(samples):
    block = RATE // 200
    threshold = max(abs(x) for x in samples) * 0.035
    active = [i for i in range(0, len(samples), block)
              if max(abs(x) for x in samples[i:i + block]) > threshold]
    groups = []
    for at in active:
        if not groups or at - groups[-1][1] > int(RATE * 0.15):
            groups.append([at, at + block])
        else:
            groups[-1][1] = at + block
    return [(max(0, a - int(RATE * 0.008)), min(len(samples), b + int(RATE * 0.16)))
            for a, b in groups if b - a > block and b - a < RATE]


def write_take(path, samples):
    peak = max(abs(x) for x in samples)
    if peak <= 0:
        raise ValueError('silent recording')
    fade = 96
    data = array.array('h', (round(max(-1, min(1, value / peak * 0.72))
                                  * min(1, i / fade, (len(samples) - 1 - i) / fade) * 32767)
                             for i, value in enumerate(samples)))
    if sys.byteorder != 'little':
        data.byteswap()
    with wave.open(str(path), 'wb') as output:
        output.setparams((1, 2, RATE, 0, 'NONE', 'not compressed'))
        output.writeframes(data.tobytes())


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--cache', type=Path, default=Path.home() / '.cache/saladin-audio-sources')
    args = parser.parse_args()
    args.cache.mkdir(parents=True, exist_ok=True)
    sources = json.loads((ROOT / 'scripts/audio_sources.json').read_text())
    for name, spec in sources.items():
        extension = '.wav' if name in ('settlement', 'battle') else '.7z'
        path = args.cache / (name + extension)
        if not path.exists():
            with urllib.request.urlopen(spec['url'], timeout=60) as response, path.open('xb') as output:
                while chunk := response.read(1048576):
                    output.write(chunk)
        if hashlib.sha256(path.read_bytes()).hexdigest() != spec['sha256']:
            raise ValueError(f'{path}: source checksum mismatch')
        if extension == '.7z' and not (args.cache / name).exists():
            destination = args.cache / name
            destination.mkdir()
            subprocess.run(['bsdtar', '-xf', str(path), '-C', str(destination)], check=True)

    output = ROOT / 'assets/audio'
    output.mkdir(parents=True, exist_ok=True)
    for name in ('settlement', 'battle'):
        path = output / (name + '.ogg')
        if not path.exists():
            subprocess.run(['ffmpeg', '-v', 'error', '-i', str(args.cache / (name + '.wav')),
                            '-map_metadata', '-1', '-af', 'loudnorm=I=-22:TP=-3:LRA=11',
                            '-ar', str(RATE), '-c:a', 'libvorbis', '-q:a', '5', str(path)], check=True)
    recordings = {
        'bow': ('weapons', 'English Longbow Shoot.wav', 3),
        'crossbow': ('weapons', 'Crossbow Shoot.wav', 3),
        'clash': ('impacts', 'Sabre Norse Sword Blade on Blade.wav', 4),
        'wood': ('impacts', 'Axe Spear Haft on Haft.wav', 3),
    }
    report = {}
    for category, (pack, filename, count) in recordings.items():
        samples = pcm(args.cache / pack / filename)
        cuts = takes(samples)
        if len(cuts) < count:
            raise ValueError(f'{filename}: expected {count} isolated performances, found {len(cuts)}')
        report[category] = []
        for index, (start, end) in enumerate(cuts[:count]):
            path = output / f'{category}-{index}.wav'
            if not path.exists():
                write_take(path, samples[start:end])
            report[category].append({'source': filename, 'start': start / RATE, 'end': end / RATE})
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
