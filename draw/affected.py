from pathlib import Path
import re,html
def supported(kind):
    codes=set()
    for item in Path(f'observations/charset-{kind}.txt').read_text().split():
        limits=item.split('-')
        codes.update(range(int(limits[0],16),int(limits[-1],16)+1))
    return codes
new=supported('desktop')-supported('before')
rows=[]
for directory in sorted(Path('draw/public').iterdir()):
    content=''.join(page.read_text() for page in directory.iterdir())
    chars=set(map(ord,html.unescape(content)))
    chars.update(int(c,16) for c in re.findall(r'\\(?:u\{?|)([0-9a-fA-F]{4,6})',content))
    included=chars & new
    if included or directory.name in ('a015','a036','b036','b052','b058'):
        rows.append(directory.name+' '+','.join(format(code,'04X') for code in sorted(included)))
assert 5<=len(rows)<1130
Path('observations/affected.txt').write_text('\n'.join(rows)+'\n')
print('Cases with newly covered characters',len(rows))
