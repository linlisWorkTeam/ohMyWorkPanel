// Standalone synthetic workbench. No server database or model calls.
import assert from "node:assert/strict";
import { createServer } from "vite";
import { chromium } from "playwright-core";

const fixture = `
import React from "react";
import { createRoot } from "react-dom/client";
import { ThemeProvider } from "/src/theme";
import "/src/shell/tokens.css";
import "/src/styles.css";
import "/src/themes.css";
import { PreviewWorkbench } from "/src/design/PreviewWorkbench";
const group = { id:"g", name:"Example", groupKind:"project", ownerMemberId:"u", workspacePath:"/example" };
const members = [
  {id:"u",kind:"user",displayName:"Owner",roleDescription:"owner"},
  {id:"a",kind:"agent",displayName:"OpenCode",roleDescription:"Developer ".repeat(60),adapter:"opencode",runtimeStatus:"ready"},
].map(m => ({...m,groupId:"g",isActive:true}));
const msg = (id,content,senderMemberId="a") => ({id,content,senderMemberId,groupId:"g",createdAt:1000,status:"completed"});
const messages = [
  ...Array.from({length:50},(_,i)=>msg("old"+i,"History "+i)),
  {...msg("conflict","Conflicting receipt"),status:"error"},
  msg("accepted","Approved answer"),msg("logonly",JSON.stringify({v:1,parts:[{channel:"artifact",text:"tool"}]})),
  msg("bad",""),msg("root","Request","u"),msg("empty",""),
  msg("long","**Result**\\n- item\\n- [site](https://example.org)\\n[file](/example/file.py)\\n"+"a".repeat(1800))
];
const runs = ["bad","empty"].map((id,i)=>({id,outputMessageId:id,rootMessageId:"root",agentMemberId:"a",
  groupId:"g",status:i?"completed":"failed",reviewStatus:i?"approved":"pending",errorMessage:i?null:"工作区校验失败"}));
for(const id of ["conflict","accepted","logonly"]){
  runs.push({...runs[1],id,outputMessageId:id,startedAt:1000});
}
createRoot(document.getElementById("root")).render(<ThemeProvider><PreviewWorkbench
 groups={[group]} current={{group,members,messages,runs}} archived={[]} view="chat" onlineUserIds={new Set()}
 senderMemberId="u" versionNotice={()=>null} canChangeRun={()=>true} connected={true} /></ThemeProvider>);
`;
// A report written by a parallel check must not trigger a Vite full reload
// between page.goto() and the first assertion in this isolated fixture.
const server = await createServer({ server:{host:"127.0.0.1",port:0,open:false,watch:null,hmr:false}, plugins:[{
  name:"synthetic-transcript", configureServer(s) {
    s.middlewares.use(async (req,res,next)=>{
      if(req.url!=="/fixture") return next();
      res.setHeader("Content-Type","text/html; charset=utf-8");
      res.end(await s.transformIndexHtml("/fixture.html",'<div id="root"></div><script type="module" src="/fixture.jsx"></script>'));
    });
  },
  resolveId(id){if(id==="/fixture.jsx") return id;},
  load(id){if(id==="/fixture.jsx") return fixture;},
}] });
let browser;
try {
  await server.listen();
  browser = await chromium.launch();
  for (const width of [1440,390]) {
    const page = await browser.newPage({viewport:{width,height:850}});
    const errors = [];
    page.on("pageerror", e=>{errors.push(e.message);console.error(e.message);});
    const origin = server.resolvedUrls.local[0];
    await page.route("**/*",route=>route.request().url().startsWith(origin) && !route.request().url().includes("/api/")
      ? route.continue() : route.abort());
    await page.goto(origin+"fixture");
    page.setDefaultTimeout(6000);
    const chat = page.locator(".transcript");
    await chat.waitFor();
    const body = await chat.innerText();
    assert.ok(body.includes("Request") && body.indexOf("Request") < body.indexOf("工作区校验失败"));
    assert.ok(body.includes("未提供正文") && !body.includes("通过审阅"));
    assert.ok(!(await chat.locator(".message").filter({hasText:"工作区校验失败"}).innerText()).includes("执行完成"));
    const accepted = chat.locator(".message").filter({hasText:"Approved answer"});
    assert.match(await accepted.innerText(),/执行完成/);
    assert.match(await accepted.innerText(),/✓ 已审阅/);
    const empty = chat.locator(".message").filter({hasText:"未提供正文"});
    assert.equal(await empty.count(),2);
    const conflict = chat.locator(".message").filter({hasText:"Conflicting receipt"});
    await conflict.getByRole("button",{name:"交付结果",exact:true}).click();
    const receipt = await conflict.innerText();
    const emptyText = await empty.allInnerTexts();

    assert.doesNotMatch(receipt,/已完成|执行完成|已审阅/);
    assert.match(receipt,/运行状态 · 失败/);
    for (const text of emptyText) {
      assert.doesNotMatch(text,/✓ 已审阅/);
      assert.match(text,/请核对交付/);
    }
    const summary = chat.locator(".longReply summary");
    assert.match(await summary.innerText(), /Result[\s\S]*item[\s\S]*site/);
    assert.doesNotMatch(await summary.innerText(), /\*\*|https?:\/\/|\[site\]/);
    await summary.click();
    assert.equal(await chat.locator(".md-body strong").last().innerText(),"Result");
    assert.equal(await chat.locator(".md-body a").count(),1);
    assert.equal(await chat.locator(".fileRef").count(),1);
    await chat.locator(".messageRefs summary").click();
    assert.equal(await chat.locator(".messageRefs code").innerText(),"/example/file.py");
    assert.equal(await chat.locator(".longReply .md-body").evaluate(el=>el.textContent.endsWith("a".repeat(1800))),true);
    const colors = await chat.evaluate(el=>{
      el.style.scrollBehavior="auto";
      return [0,0.5,1].map(t=>{
        el.scrollTop=t*el.scrollHeight;
        const css=getComputedStyle(el);
        return [css.color,css.backgroundColor,el.scrollWidth<=el.clientWidth+1,el.scrollTop];
      });
    });
    console.log(width,colors);
    assert.ok(colors[2][3]>1000 && colors.every(([fg,bg,fit])=>fit && fg!==bg && bg!== "rgba(0, 0, 0, 0)" && bg===colors[0][1]));
    if(width===390) await page.locator(".membersBtn").click();
    const owner=page.locator(".memberRow").filter({hasText:"Owner"});
    await owner.waitFor();
    assert.match(await owner.innerText(),/未绑定账号/);
    assert.equal(await owner.locator(".avatar").evaluate(el=>getComputedStyle(el,"::after").display),"none");
    if (width===1440) {
      await chat.locator(".message").filter({hasText:"工作区校验失败"}).locator(".bubble").click();
      const detail = page.locator(".rightCard").filter({hasText:"清除选择"});
      assert.match(await detail.innerText(),/执行失败/);
      assert.doesNotMatch(await detail.innerText(),/completed/);
      await conflict.locator(".bubble").click();
      assert.match(await page.locator(".rightCard").filter({hasText:"关联运行"}).innerText(),/状态：执行失败/);
      await page.getByRole("button",{name:"执行详情 ↗"}).click();
      assert.equal(await page.getByRole("dialog").locator(".tag").first().innerText(),"执行失败");
      await page.keyboard.press("Escape");
      await page.locator("#mobilePreview").click();
      await page.locator(".app.phone .membersBtn").click();
      await owner.waitFor();
    }
    assert.deepEqual(errors,[]);
    await page.close();
  }
} finally {
  await browser?.close();
  await server.close();
}
