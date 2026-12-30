import shutil
import subprocess

ELF = b"\x7fELF"
MACH_O = (b"\xcf\xfa\xed\xfe", b"\xca\xfe\xba\xbe", b"\xca\xfe\xba\xbf")


def run(*command):
    subprocess.run([str(word) for word in command], check=True)


def split(program, symbols, built=None):
    with program.open("rb") as file:
        magic = file.read(4)
    kept = symbols / program.name
    if magic == ELF:
        if not subprocess.run(["nm", program], capture_output=True, check=True).stdout:
            return
        kept = kept.with_name(program.name + ".debug")
        symbols.mkdir(parents=True, exist_ok=True)
        run("objcopy", "--only-keep-debug", program, kept)
        kept.chmod(0o644)
        run("objcopy", "--strip-unneeded", f"--add-gnu-debuglink={kept}", program)
    elif magic in MACH_O:
        kept = kept.with_name(program.name + ".dSYM")
        symbols.mkdir(parents=True, exist_ok=True)
        run("xcrun", "dsymutil", program, "-o", kept)
        run("xcrun", "strip", "-x", "-S", program)
        run("xcrun", "codesign", "--force", "--sign", "-", program)
    elif (pdb := (built or program).with_name(program.stem.replace("-", "_") + ".pdb")).is_file():
        symbols.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(pdb, symbols / pdb.name)

