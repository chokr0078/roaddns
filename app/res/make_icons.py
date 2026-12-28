"""아이콘 두 개를 그린다. 세 조각으로 나뉘어 가는 화살표 — 켜짐은 파스텔 파랑, 꺼짐은 회색.
    python -X utf8 app/res/make_icons.py [미리 볼 폴더]
"""
import pathlib, sys
from PIL import Image, ImageDraw
HERE = pathlib.Path(__file__).parent
N = 1024
W = (28, 38, 64)


def draw(top, bottom):
    mask = Image.new('L', (N, N)); ImageDraw.Draw(mask).rounded_rectangle([40, 40, 984, 984], 220, fill=255)
    ramp = Image.linear_gradient('L').resize((N, N)); im = Image.composite(Image.new('RGB', (N, N), bottom), Image.new('RGB', (N, N), top), ramp).convert('RGBA')
    im.putalpha(mask); d = ImageDraw.Draw(im)
    h = 74
    d.rounded_rectangle([170, 512 - h, 300, 512 + h], 30, fill=W)
    d.rounded_rectangle([372, 512 - h, 502, 512 + h], 30, fill=W)
    d.polygon([(574, 512 - h), (640, 512 - h), (640, 290), (872, 512), (640, 734), (640, 512 + h), (574, 512 + h)], fill=W)
    return im


sheet = Image.new('RGB', (600, 560), (32, 32, 32))
for row, (name, *back) in enumerate((('on', (182, 211, 252), (124, 165, 236)), ('off', (166, 172, 184), (124, 131, 146)))):
    im = draw(*back)
    sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
    small = [im.resize((s, s), Image.LANCZOS) for s in sizes]
    small[-1].save(HERE / f'{name}.ico', sizes=[(s, s) for s in sizes], append_images=small[:-1])
    x = 10
    for s in (256, 128, 48, 32, 16):
        i = small[sizes.index(s)]; sheet.paste(i, (x, 10 + row * 276), i); x += s + 14
if len(sys.argv) > 1:
    sheet.save(pathlib.Path(sys.argv[1]) / 'icons.png')
