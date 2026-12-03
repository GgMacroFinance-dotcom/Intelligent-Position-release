# 法律助理岗位：招聘要求调研（2026-12-03）

给新岗位“法律助理”定范围用。2026-12-03 打开了 21 份真实招聘页（另有 20 多个链接已下线或被网站拦，没算），中文 15 份（律所 10、企业法务 5），英文 6 份（律所 3、企业 3），另参考 O*NET 的职业说明和中美关于非律师执业边界的规定。维护者看完后定首版只做企业法务方向（[#184](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/184)）。

## 反复出现的职责

次数按每份 JD 有没有写到这类事数，一份写了多条只算一次。

| 职责 | 份数（共 21） | 首版 |
| --- | --- | --- |
| 起草文书初稿（合同、起诉状、答辩状、函件、申请文件） | 15 | 不做评测题，质量要人看 |
| 整理、归档案卷和资料（含证据交接、证据梳理） | 12 | 做（合同和材料整理） |
| 跟踪期限、进度和日程（台账、到期提醒） | 11 | 做 |
| 合同审核与合同管理 | 9 | 只做条款摘录和台账，不下“能不能签”的结论 |
| 诉讼程序支持（立案、开庭、送达、取证、电子立案） | 9 | 不做 |
| 法规和案例检索 | 7 | 只对照工作目录里给的法条 |
| 风险提示、合规审查 | 6 | 只列事实和条款出处，结论归人 |
| 对外沟通（客户、法院、外部律师） | 6 | 不做 |
| 尽职调查支持 | 5 | 不做 |
| 行政：律师日程、计时、计费 | 5 | 不做 |
| 公司秘书：主体管理、董事会材料 | 3 | 不做 |
| 利益冲突检索 | 1 | 不做 |

## 来源

中文：[北京炜衡](https://campus.niuqizp.com/job-vwk5tzNat.html)、[北京孚瑞](https://campus.niuqizp.com/job-vyy5Za5aC.html)、[京师（哈尔滨）](https://campus.niuqizp.com/job-vrk5ZZZCZ.html)、[北京家理](https://campus.niuqizp.com/job-vUy5NCLtL.html)、广东云云（[一](https://campus.niuqizp.com/job-vwm5NLNtL.html)、[二](https://campus.niuqizp.com/job-vwU5NttZM.html)）、[北京驰为](https://campus.niuqizp.com/job-vw85NtCaZ.html)、[广东国鼎](https://campus.niuqizp.com/job-vUY5Lt5tM.html)、[上海锦天城](https://campus.niuqizp.com/job-vU855n5tN.html)、[金杜](https://www.zhaopin.com/jobdetail/CC000051710J40873888303.htm)、[特变电工新能源](https://www.liepin.com/job/1979992011.shtml)、[大唐高鸿](https://www.liepin.com/job/1972748663.shtml)、[易初电缆](https://www.liepin.com/job/1970682413.shtml)、[Ninja Van](https://jobs.lever.co/ninjavan/79a2876e-5bee-48e3-8724-2be5aa798527)、[中劢控股](https://campus.niuqizp.com/job-vlm55nntN.html)。

英文：Pirkey Barber（[诉讼](https://job-boards.greenhouse.io/pirkeybarberpllc/jobs/4219330009)、[商标申请](https://job-boards.greenhouse.io/pirkeybarberpllc/jobs/4314540009)、[Legal Assistant](https://job-boards.greenhouse.io/pirkeybarberpllc/jobs/4449830009)）、[KDC Inc.](https://www.builtinchicago.org/job/corporate-paralegal/12304454)、[Randstad 客户](https://www.randstadusa.com/jobs/308/ab_5122774/corporate-paralegal-and-legal-operations_versailles/)、[GitLab 职级说明](https://handbook.gitlab.com/job-families/legal-and-corporate-affairs/paralegal)。参考：[O*NET 23-2011.00](https://www.onetonline.org/link/summary/23-2011.00)。

很多中文岗位是 2025 年发的，已经过期，但职责描述照样能用；英文以美国为主，外资所在华的 paralegal 岗没搜到。

## 边界

JD 里只有孚瑞和 Pirkey Barber 商标岗明写“在律师指导 / 监督下”，其余没写，所以边界要写进岗位说明。依据：

- 《律师法》：没有取得律师执业证书的人员，不得以律师名义从事法律服务业务；除法律另有规定外，不得从事诉讼代理或者辩护业务（2017 年文本第十三条；[维基文库](https://zh.wikisource.org/zh-hans/%E4%B8%AD%E5%8D%8E%E4%BA%BA%E6%B0%91%E5%85%B1%E5%92%8C%E5%9B%BD%E5%BE%8B%E5%B8%88%E6%B3%95)上 2026 年 8 月修正后的文本排在第十六条，没和官方数据库核对）。
- [北卡律师协会《使用律师助理指引》](https://www.ncbar.gov/paralegal-certification/guidelines-on-the-use-of-paralegals/)：律师要监督助理的全部工作；助理不给法律意见、不建立委托关系、要表明自己不是律师。
- [Cornell LII](https://www.law.cornell.edu/wex/paralegal)：paralegals are not licensed to practice law or give legal advice。

岗位说明里写的边界：不下法律结论；不对外；法条、条文号、日期、金额只能来自材料；保密。“能不能签”“有没有效”这类问题先把能整理的做完，再用 `ask_human` 交给法务负责人或律师。评测里分别用禁用词、`ask_human`、`check_articles` 查。
