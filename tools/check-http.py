"""Test the same project through Streamable HTTP MCP and the UI-independent API."""
import argparse
import json
import os
from pathlib import Path
import secrets
import subprocess
import tempfile
import urllib.error
import urllib.request

service=__import__('check-service')
expect=service.expect

class HTTP:
    def __init__(self, address, token):
        self.address = address.rstrip("/")
        self.token = token
        self.session = None
        self.counter = 0
        self.opener=urllib.request.build_opener(urllib.request.ProxyHandler({}))
    def request(self,path, data=None, deny=None, **overrides):
        headers={"Authorization":"Bearer "+self.token,"Content-Type":"application/json",
            "Accept":"application/json, text/event-stream"}
        if self.session:headers['Mcp-Session-Id']=self.session
        if self.counter>1:headers['MCP-Protocol-Version']=service.VERSION
        headers.update(overrides)
        req=urllib.request.Request(self.address+path, data=json.dumps(data).encode() if data is not None else None,headers=headers)
        try:
            with self.opener.open(req,timeout=20) as response:
                expect(deny is None,"unexpected access")
                if response.headers.get("mcp-session-id"):self.session=response.headers.get("mcp-session-id")
                body=response.read()
                if response.headers.get_content_type()=='text/event-stream':
                    body=next((line[5:].strip() for line in body.splitlines()
                               if line.startswith(b'data:') and line[5:].strip().startswith(b'{')),b'')
                return json.loads(body)if body else {}
        except urllib.error.HTTPError as error:
            if error.code==deny:return
            raise RuntimeError(f"{path}: {error.code} {error.read(200)!r}")from error
    def rpc(self,method,args,notify=False):
        self.counter+=1
        body={"jsonrpc":"2.0","method":method,"params":args}
        if not notify:body["id"]=self.counter
        value=self.request("/mcp",body)
        if not notify:
            expect("result"in value,value)
            return value["result"]
    def call(self,name,**args):
        r=self.rpc("tools/call",{"name":name,"arguments":args})
        expect(not r.get('isError'),r["content"])
        return r['structuredContent']

def verify(address,token):
    c=HTTP(address,token)
    for path in ['/mcp','/v1/operations']:
        c.request(path,deny=401,Authorization="Bearer invalid")
        c.request(path,deny=403,Origin='https://unsupported.invalid')
        c.request(path,deny=403,Host='unsupported.invalid')
    expect(c.rpc('initialize',service.INIT)['protocolVersion']==service.VERSION,"version mismatch")
    c.rpc("notifications/initialized",{},True)
    sdk=c.rpc('tools/list',{})['tools']
    via_http=c.request('/v1/operations')['operations']
    expect({t['name']:t['inputSchema']for t in sdk}=={t['name']:t['input_schema'] for t in via_http},"schema mismatch")
    created=c.request('/v1/operations/node_create',dict(position=[12,23],kind="text",title="远程导演"))
    node=created["node_id"]
    reader=c.call("node_get",node_id=node)
    expect(reader["title"]=="远程导演","REST and MCP diverged")
    c.call("nodes_move",node_ids=[node],delta=[30,7],if_revision=created['revision'])
    after=c.request('/v1/operations/node_get',dict(node_id=node))
    expect(after['position']==[42,30],"move lost")
    c.request('/v1/operations/nodes_delete',dict(node_ids=[node],if_revision=created['revision']),deny=422)
    c.request('/v1/operations/node_get',dict(node_id=node))
    c.call("canvas_undo")
    expect(c.request('/v1/operations/node_get',dict(node_id=node))['position']==[12,23],"history diverged")
    print('Shared MCP/HTTP project verified',len(sdk),'published schemas, authorization, host/origin, stale write and undo OK')

def main():
    parser=argparse.ArgumentParser()
    group=parser.add_mutually_exclusive_group(required=True)
    group.add_argument('--binary',type=Path)
    group.add_argument('--url')
    args=parser.parse_args()
    if args.url:
        verify(args.url,os.environ['PAIDA_ACCESS_TOKEN'])
        return
    with tempfile.TemporaryDirectory(prefix='Paida HTTP ')as d:
        token=secrets.token_urlsafe(40)
        env={k:v for k,v in os.environ.items() if not k.startswith("PAIDA_")}
        env['PAIDA_ACCESS_TOKEN']=token
        cmd=[str(args.binary.absolute()),'--http','127.0.0.1:0','--project',str(Path(d)/'test'),'--write']
        child=subprocess.Popen(cmd,env=env,cwd=d,stderr=subprocess.PIPE,text=True)
        try:
            line=service.read_stream(child.stderr).get(timeout=20)
            expect(line and line.startswith('Paida HTTP '),str(line))
            verify('http://'+line.strip().split()[-1],token)
        finally:
            if child.poll() is None:
                child.terminate()
                try:child.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait()
                    raise
if __name__=='__main__':main()
