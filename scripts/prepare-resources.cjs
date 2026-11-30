const fs=require('node:fs/promises');
const path=require('node:path');
const {prepareSpeech}=require('./prepare-speech.cjs');

async function prepare(){
 const [major,minor]=process.versions.node.split('.').map(Number);
 if(major<22||major===22&&minor<12)throw new Error('Build with Node.js 22.12 or later.');
 const root=path.resolve(__dirname,'..'),runtime=path.join(root,'resources','runtime');
 await fs.rm(runtime,{recursive:true,force:true});
 await fs.mkdir(runtime,{recursive:true});
 for(const name of ['main.cjs','lib','schemas','LICENSE','THIRD-PARTY-NOTICES.txt'])
  await fs.cp(path.join(root,name),path.join(runtime,name),{recursive:true});
 const node=path.join(runtime,process.platform==='win32'?'node.exe':'node');
 await fs.copyFile(process.execPath,node);
 if(process.platform!=='win32')await fs.chmod(node,0o755);
 const license=await fetch(`https://raw.githubusercontent.com/nodejs/node/${process.version}/LICENSE`,{signal:AbortSignal.timeout(30000)});
 if(!license.ok)throw new Error('Could not retrieve the bundled Node runtime license.');
 await fs.writeFile(path.join(runtime,'Node-LICENSE'),await license.text());
 const speech=await prepareSpeech(root);
 const manifest={node:process.version,platform:process.platform,arch:process.arch,engine:'sherpa-onnx',model:'nemotron-speech-streaming-en-0.6b',worker:path.relative(runtime,speech.worker).split(path.sep).join('/')};
 await fs.writeFile(path.join(runtime,'manifest.json'),JSON.stringify(manifest,null,2)+'\n');
 console.log('Prepared Tauri backend, Node runtime, native worker, and Nemotron model.');
}
prepare().catch(error=>{console.error(error.message);process.exitCode=1;});
