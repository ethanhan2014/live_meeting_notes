const {createInterface}=require('node:readline');
const lines=createInterface({input:process.stdin});
let configuration;
function emit(value){process.stdout.write(JSON.stringify(value)+'\n');}
lines.on('line',line=>{
 const {id,method,value}=JSON.parse(line);
 if(method==='load'){configuration=value;emit({event:'progress',value:'Loading speech model…'});emit({id,value:{ready:true}});}
 else if(method==='transcribe')emit({id,value:[{start:0,end:1,text:`${configuration.speechModel}|${configuration.threads}|${configuration.cache}`,words:[{start:0,end:1,word:' Hello world'}]}]});
 else if(method==='capture-stop'){emit({event:'audio',value:{pcm:[0.1,0.2]}});emit({id,value:null});}
 else if(method==='hang'){}
 else if(method==='devices')emit({id,value:[{id:'mic',name:'Microphone'}]});
 else emit({id,error:`Unsupported method: ${method}`});
});
