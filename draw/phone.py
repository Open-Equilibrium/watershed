import asyncio,os
from pathlib import Path
async def open_app(reader,writer):
    way,name=(await reader.readline()).decode().strip().split(':',1)
    if name not in {d.name for d in Path('target/release/examples/fixtures').iterdir()}:
        writer.close()
        return
    child=await asyncio.create_subprocess_exec('target/release/examples/app_lab','serve',name,env=dict(os.environ,**({'LIQUID_TRIAL_PAGE':'1'} if way=='B' else {})),stdin=asyncio.subprocess.PIPE,stdout=asyncio.subprocess.PIPE)
    async def copy(source,dest):
        while b:=await source.read(65536):
            dest.write(b)
            await dest.drain()
    tasks=[asyncio.create_task(copy(reader,child.stdin)),asyncio.create_task(copy(child.stdout,writer))]
    try:
        await asyncio.wait(tasks,return_when=asyncio.FIRST_COMPLETED)
    finally:
        for t in tasks:t.cancel()
        child.stdin.close()
        writer.close()
        await child.wait()
async def main():
    os.environ['APP_WORKER']=str(Path('target/release/liquid-app-worker').resolve())
    server=await asyncio.start_server(open_app,'127.0.0.1',43453)
    async with server:await server.serve_forever()
asyncio.run(main())
