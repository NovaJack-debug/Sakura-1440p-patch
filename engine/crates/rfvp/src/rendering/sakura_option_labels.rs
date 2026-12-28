//! Text for the three original OPTION layouts. Check decoded pixels rather
//! than the HCB revision: an override can replace a single atlas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Language {
    Meng,
    Steam,
    Official,
    Japanese,
}
use Language::*;

pub(super) fn sheet(page: usize, crc: u32) -> Option<Language> {
    match (page, crc) {
        (1, 0x53017c4c) | (2, 0xf20e2855) | (3, 0x304de93a) => Some(Meng),
        (1, 0x56e9d1e5) | (2, 0x34a0163e) | (3, 0x8800ba70) => Some(Steam),
        (1, 0x1bf99005) | (2, 0x454b635f) | (3, 0x5a20ad90) => Some(Japanese),
        _ => None,
    }
}

pub(super) fn buttons(crc: u32) -> Option<Language> {
    match crc {
        0x4f1ba5a0 => Some(Meng),
        0x5d861d9f => Some(Steam),
        0xb1c8448a => Some(Official),
        0xed5cbcaa => Some(Japanese),
        _ => None,
    }
}

pub(super) struct Portraits {
    pub lang: Option<Language>,
    anonymous: bool,
    second: bool,
    short: bool,
}

impl Portraits {
    // None is an unused slot. Each 2x2 group has a locked portrait at
    // bottom right, even when a translation baked a name below the '?'.
    pub(super) fn caption(&self, row: usize, col: usize) -> Option<&'static str> {
        let index = (if self.second { 8 } else { 0 }) + row / 2 * 4 + col / 2;
        if index >= 15 || (self.short && index > 12) {
            return None;
        }
        let locked = row % 2 == 1 && col % 2 == 1;
        // The two gender groups stay named on anonymous sheets.
        if locked || (self.anonymous && index < 13) {
            return Some("???");
        }
        Some(self.lang?.names()[index])
    }
}

pub(super) fn portraits(name: &str, crc: u32) -> Option<Portraits> {
    let lang = match (name, crc) {
        ("opt_m_pts1", 0xb8018d64)
        | ("opt_m_pts2", 0xeea4eeec)
        | ("opt_s_pts1", 0x93621f41)
        | ("opt_s_pts2", 0x6db794fb)
        | ("opt_o_pts2", 0xa8859092) => Some(Meng),
        ("opt_m_pts1", 0x2a3e957d)
        | ("opt_m_pts2", 0x729dce79)
        | ("opt_s_pts1", 0xc96688b1)
        | ("opt_s_pts2", 0x83ab34da)
        | ("opt_o_pts2", 0x11554510) => Some(Steam),
        ("opt_m_pts1", 0xbc828023)
        | ("opt_m_pts2", 0x4dcf60e4)
        | ("opt_s_pts1", 0x97e11206)
        | ("opt_s_pts2", 0x08f60583)
        | ("opt_o_pts2", 0xd251c0ca) => Some(Japanese),
        // Sheets without any names are identical across languages.
        ("opt_o_pts1", 0xec7abf68)
        | ("opt_v_pts1", 0xba548455)
        | ("opt_v_pts2", 0x9768a5ad) => None,
        _ => return None,
    };
    Some(Portraits {
        lang,
        anonymous: name.starts_with("opt_o") || name.starts_with("opt_v"),
        second: name.ends_with('2'),
        short: name.starts_with("opt_s") || name.starts_with("opt_v"),
    })
}

impl Language {
    pub(super) fn title(self, page: usize) -> &'static str {
        (match self {
            Meng => [
                "- 系统・画面设置 -",
                "- 音量・文本设置 -",
                "- 角色个性化设置 -",
            ],
            Japanese => [
                "- システム・演出の設定 -",
                "- 音量・メッセージの設定 -",
                "- キャラクター別の音量設定 -",
            ],
            _ => [
                "- 系统・画面等设置 -",
                "- 音量・文本信息等设置 -",
                "- 角色单独音量设置 -",
            ],
        })[page - 1]
    }
    pub(super) fn rows(self, page: usize) -> &'static [&'static str; 18] {
        match (self, page) {
            (Meng, 1) => &[
                "显示模式",
                "右键功能",
                "鼠标移动",
                "鼠标自动隐藏",
                "鼠标样式",
                "窗口未激活时状态",
                "窗口展示速度",
                "左下小人物展示速度",
                "事件・背景展示速度",
                "人物立绘渐变速度",
                "FVP缩放效果",
                "换行效果省略情景",
                "环境效果",
                "背景自动对焦",
                "文本框背景色",
                "操作确认弹窗",
                "",
                "",
            ],
            (Japanese, 1) => &[
                "画面モード",
                "右クリックの動作",
                "マウスカーソルの移動",
                "マウスカーソルの自動消去",
                "マウスカーソルのデザイン",
                "ウィンドウ非アクティブ時の動作",
                "ウィンドウの表示エフェクト",
                "バストショットの表示エフェクト",
                "イベント・背景の表示エフェクト",
                "画面の視点演出",
                "FVP拡縮演出",
                "演出を改行で省略",
                "自然現象の演出",
                "背景のオートフォーカス",
                "時間帯のフィルター効果",
                "確認ダイアログの表示",
                "",
                "",
            ],
            (_, 1) => &[
                "画面模式",
                "右键点击操作",
                "鼠标光标的移动",
                "鼠标光标的自动隐藏",
                "鼠标光标的样式",
                "游戏窗口非活动时的操作",
                "窗口显示特效",
                "人物显示特效",
                "背景显示特效",
                "画面视角特效",
                "FVP缩放特效",
                "通过换行跳过特效",
                "自然现象特效",
                "背景自动对焦",
                "时间段滤镜效果",
                "确认窗口的显示",
                "",
                "",
            ],
            (Meng, _) => &[
                "主音量",
                "BGM",
                "角色声音",
                "效果音",
                "环境音",
                "系统效果音",
                "文本显示速度",
                "旁白显示速度",
                "自动播放速度",
                "文本字体",
                "文本框透明度",
                "",
                "可快进文本",
                "Ctrl可快进文本",
                "已读文本效果",
                "选项后解除自动播放",
                "翻页时声音停止",
                "语音播放时BGM音量",
            ],
            (Japanese, _) => &[
                "マスターボリューム",
                "ＢＧＭ",
                "ボイス",
                "効果音",
                "環境音",
                "システム効果音",
                "メッセージの表示速度",
                "モノローグのオートプレイ速度",
                "台詞のオートプレイ速度",
                "メッセージフォント",
                "メッセージの透過度",
                "",
                "スキップの動作",
                "Ctrlキーのスキップ動作",
                "既読メッセージ時の演出",
                "選択肢でのスキップ・オートプレイ解除",
                "改行時、再生中の音声を停止",
                "音声再生時のBGM音量",
            ],
            _ => &[
                "主音量",
                "背景音乐",
                "角色语音",
                "效果音",
                "环境音",
                "系统提示音",
                "文本显示速度",
                "独白自动播放速度",
                "台词自动播放速度",
                "文本字体",
                "文本窗口透明度",
                "",
                "快进功能设置",
                "Ctrl键快进功能设置",
                "已读文本特效处理",
                "选择出现时的快进/自动播放中断",
                "换行时的语音中断设置",
                "语音播放时BGM音量",
            ],
        }
    }
    pub(super) fn confirms(self) -> &'static [&'static str; 7] {
        match self {
            Meng => &[
                "快速读档",
                "覆盖存档",
                "删除存档",
                "回到上一场景",
                "初始化设置",
                "回到标题",
                "结束游戏",
            ],
            Japanese => &[
                "クイックロード",
                "セーブデータの上書き",
                "セーブデータの削除",
                "直前のシーンへ戻る",
                "設定の初期化",
                "タイトルへ戻る",
                "ゲームの終了",
            ],
            _ => &[
                "快速读取",
                "覆盖存档",
                "删除存档",
                "返回上一场景",
                "初始化设置",
                "回到标题界面",
                "结束游戏",
            ],
        }
    }
    pub(super) fn voice(self) -> [&'static str; 2] {
        match self {
            Meng => ["文本颜色", "音量"],
            Japanese => ["選択キャラクターの台詞文字色", "選択キャラクターのボイス"],
            _ => ["选择角色台词的文本颜色", "选定角色台词的语音音量"],
        }
    }
    pub(super) fn tabs(self) -> [&'static str; 3] {
        match self {
            Meng => ["系统・画面设置", "音量・文本设置", "角色单独设置"],
            Japanese => [
                "システム・演出の設定",
                "音量・メッセージの設定",
                "キャラクター別の音量設定",
            ],
            _ => ["系统・画面等设置", "音量・文本信息设置", "角色单独音量设置"],
        }
    }
    pub(super) fn reset(self) -> &'static str {
        match self {
            Meng => "还原初始设置",
            Japanese => "設定の初期化",
            _ => "初始化设置",
        }
    }
    pub(super) fn picker(self) -> &'static str {
        match self {
            Meng => "字体选择",
            Japanese => "フォント選択",
            _ => "选择文件",
        }
    }
    pub(super) fn controls(self) -> [&'static str; 34] {
        match self {
            Meng => [
                "窗口化",
                "全屏",
                "固定全屏",
                "消去对话框",
                "打开菜单",
                "有",
                "无",
                "不消失",
                "5 秒",
                "10 秒",
                "20 秒",
                "默认",
                "第一种",
                "第二种",
                "停止",
                "不停止",
                "常规",
                "高速",
                "无",
                "所有",
                "仅场景",
                "仅H场景",
                "无",
                "仅空余",
                "所有",
                "无",
                "仅跳过已读",
                "跳过全部",
                "不省略",
                "省略",
                "不解除",
                "解除",
                "降低",
                "不降低",
            ],
            Japanese => [
                "ウィンドウ",
                "フルスクリーン",
                "固定スクリーン",
                "ウィンドウの消去",
                "メニューを開く",
                "あり",
                "なし",
                "しない",
                "5 秒",
                "10 秒",
                "20 秒",
                "システム",
                "タイプ 1",
                "タイプ 2",
                "停止する",
                "停止しない",
                "通常",
                "高速",
                "なし",
                "すべて",
                "イベントのみ",
                "Ｈイベントのみ",
                "なし",
                "スペースのみ",
                "すべて",
                "しない",
                "既読のみスキップ",
                "全てスキップ",
                "省略しない",
                "省略する",
                "解除しない",
                "解除する",
                "下げる",
                "下げない",
            ],
            _ => [
                "窗口",
                "全屏",
                "固定全屏",
                "隐藏对话框",
                "打开菜单栏",
                "有",
                "无",
                "不隐藏",
                "5 秒",
                "10 秒",
                "20 秒",
                "系统默认",
                "样式 1",
                "样式 2",
                "暂停",
                "不暂停",
                "普通",
                "高速",
                "无",
                "全部",
                "仅普通事件",
                if self == Steam { "" } else { "仅H事件" },
                "无",
                "仅空格键",
                "所有操作",
                "不跳过",
                "仅快进已读",
                "全部快进",
                "不省略",
                "省略",
                "不中断",
                "中断",
                "降低",
                "不降低",
            ],
        }
    }
    pub(super) fn names(self) -> [&'static str; 15] {
        match self {
            Japanese => [
                "クロ",
                "柊 ハル",
                "杏藤 千和",
                "夜月 姫織",
                "ましろ",
                "冬月 十夜",
                "陽向井 あさひ",
                "兎蛙 あず咲",
                "ナナ",
                "兎蛙 智仁",
                "ソル",
                "ナハト",
                "奏 大雅",
                "その他男性",
                "その他女性",
            ],
            _ => [
                "小黑",
                "柊 春",
                "杏藤 千和",
                "夜月 姬织",
                "真白",
                "冬月 十夜",
                "阳向井 朝日",
                "兔蛙 梓咲",
                "七七",
                "兔蛙 智仁",
                "索尔",
                if self == Meng {
                    "纳哈特"
                } else {
                    "纳赫特"
                },
                "奏 大雅",
                "其他男性",
                "其他女性",
            ],
        }
    }
}
