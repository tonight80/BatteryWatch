unsafe fn block(dc:HDC,x:i32,y:i32,right:i32,bottom:i32,color:u32){
 let brush=CreateSolidBrush(color);FillRect(dc,&RECT{left:x,top:y,right,bottom},brush);DeleteObject(brush);
}
const INK:u32=0xf5f2e9;
const SOFT:u32=0xc4b9ad;
const MINT:u32=0xc7e894;
const CARD:u32=0x342e29;
unsafe fn draw(h:HWND){
 let mut ps=std::mem::zeroed();let dc=BeginPaint(h,&mut ps);SetBkMode(dc,TRANSPARENT as i32);
 block(dc,0,0,478,436,0x231e19);
 PANEL.with(|state|{let p=state.borrow();
 label(dc,22,17,20,INK,"BatteryWatch");
 label(dc,293,20,15,MINT,&p.title);
 block(dc,20,93,454,364,CARD);
 match p.page {
 0=>{
 label(dc,40,111,15,SOFT,"Заряд сейчас");label(dc,38,132,52,INK,&p.percent);
 let fraction=p.percent.split_whitespace().next().and_then(|v|v.parse::<f64>().ok()).unwrap_or_default()/100.;
 block(dc,41,203,431,211,0x51483e);block(dc,41,203,41+(390.*fraction.clamp(0.,1.)) as i32,211,MINT);
 label(dc,40,234,19,INK,&p.eta);label(dc,40,296,15,SOFT,if p.title=="Зарядка"{"Мощность зарядки"}else{"Расход от батареи"});
 label(dc,287,282,30,MINT,&p.power);
 }
 1=>{
 label(dc,40,113,16,SOFT,"Ёмкость относительно заводской");
 let (design,full)=p.caps;
 let ratio=design.zip(full).map(|(d,f)|100.*f as f64/d as f64);
 label(dc,39,137,42,MINT,&ratio.map(|r|format!("{r:.0} %")).unwrap_or_else(||"Нет оценки".into()));
 let wh=|v:Option<i32>|v.map(|n|format!("{:.1} Вт·ч",n as f64/1000.)).unwrap_or_else(||"Нет данных".into());
 for (y,key,value) in [(207,"Заводская ёмкость",wh(design)),(244,"При полном заряде",wh(full))]{label(dc,40,y,17,SOFT,key);label(dc,298,y,18,INK,&value);}
 let verdict=match ratio{Some(r) if r<80.=>"Ёмкость заметно снизилась.",Some(r) if r<99.5=>"Часть исходной ёмкости утрачена.",Some(_)=>"Ёмкость на уровне заводской или выше.",None=>"Контроллер не передал данные для оценки."};
 label(dc,40,299,17,INK,verdict);label(dc,40,329,15,SOFT,"Оценка износа по данным Windows.");
 }
 2=>{
 label(dc,40,110,18,INK,"Мощность за последние сутки");
 label(dc,40,140,14,MINT,"Разряд");label(dc,119,140,14,0x86bff3,"Зарядка");
 let end=data::now();let start=end.saturating_sub(86400);let mut bins=[[0f64;2];48];let mut sum=0.;let mut count=0;
 for &(t,w,charge) in &p.history{if (start..=end).contains(&t){let bin=((t-start)/1800).min(47) as usize;bins[bin][charge as usize]=bins[bin][charge as usize].max(w);if !charge{sum+=w;count+=1;}}}
 let peak=bins.iter().flatten().copied().fold(0.,f64::max);
 block(dc,40,250,425,251,SOFT);if peak>0.{for (i,pair) in bins.iter().enumerate(){for (j,v) in pair.iter().enumerate(){let x=40+i as i32*8+j as i32*4;if *v>0.{block(dc,x,250-(76.*v/peak).ceil() as i32,x+3,250,if j==0{MINT}else{0x86bff3});}}}}
 label(dc,40,257,14,SOFT,"24 ч назад");label(dc,365,257,14,SOFT,"Сейчас");
 label(dc,40,292,16,INK,&if peak>0.{format!("Пик за полчаса · шкала до {peak:.1} Вт")}else{"Ожидание данных о мощности".into()});
 label(dc,40,324,16,SOFT,&if count>0{format!("Средний расход по замерам · {:.1} Вт",sum/count as f64)}else{"Пока нет замеров разряда".into()});
 }
 _=>{label(dc,40,112,22,INK,"Запуск вместе с Windows");label(dc,40,156,16,SOFT,"После входа в систему приложение будет");label(dc,40,181,16,SOFT,"собирать статистику в трее.");label(dc,40,276,16,MINT,&p.setting);label(dc,40,320,15,SOFT,"Интервал записи · 1 минута");}
 }
 label(dc,23,386,15,SOFT,if p.warning.is_empty(){"Нажмите вне панели, чтобы свернуть в трей"}else{&p.warning});
 });EndPaint(h,&ps);
}
unsafe fn page(h:HWND,index:usize){
 PANEL.with(|p|{let mut p=p.borrow_mut();p.page=index;
 if index==1{p.caps=data::capacities();}
 if index==3{p.setting=match data::startup(){Ok(true)=>"Автозапуск включён",Ok(false)=>"Автозапуск выключен",Err(_)=>"Нет доступа к настройке"}.into();}
 });
 ShowWindow(GetDlgItem(h,9),if index==3{SW_SHOW}else{SW_HIDE});
 InvalidateRect(h,null(),0); for id in 5..=9 {InvalidateRect(GetDlgItem(h,id),null(),0);}
}
unsafe fn draw_button(b:&windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT){
 let id=b.CtlID as usize;
 let active=PANEL.with(|p|id==p.borrow().page+5);
 let names=["Обзор","Состояние","История","Настройки","Переключить автозапуск"];
 let Some(text)=id.checked_sub(5).and_then(|i|names.get(i)) else{return;};
 let rect=b.rcItem;
 block(b.hDC,0,0,rect.right,rect.bottom,if active||id==9{0x504b38}else{CARD});
 SetBkMode(b.hDC,TRANSPARENT as i32);
 label(b.hDC,if id==9{19}else{10},5,16,if active||id==9{MINT}else{SOFT},text);
 if active{block(b.hDC,0,rect.bottom-2,rect.right,rect.bottom,MINT);}
 if b.itemState & 16 !=0{DrawFocusRect(b.hDC,&rect);}
}

