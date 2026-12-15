//! 按 loop-resource-transfer.ko 的观察点打印 use、词法析构和 exit。
#[path = "../../../../crates/lang-frontend-kernel/tests/fixtures/scoped_loop.rs"]
mod scoped_loop;

use lang_frontend_kernel::cleanup::ResourceId;
use lang_frontend_kernel::cleanup::trace::{Disposition, Replay};
use lang_frontend_kernel::input::{Edge, Op};

fn main() {
    let cfg = scoped_loop::loop_input();
    let checked = Replay::new(&cfg).expect("样例图的所有权和存储寿命应有效");
    for rounds in 0..=2 {
        let path = scoped_loop::path(rounds);
        let events = checked.replay(&path).expect("样例路径可重放");
        let mut drops = events.into_iter();
        let mut round = 0;
        for (step, &id) in path.iter().enumerate() {
            let block = &cfg.blocks[id];
            for (index, statement) in block.statements.iter().enumerate() {
                match statement.op {
                    Op::Transfer { from: 0, to: 1 } => {
                        round += 1;
                        println!("use\n{round}");
                    }
                    Op::StorageDead(1) => {
                        let event = drops.next().expect("moved 的寿命结束时应有资源");
                        assert_eq!((event.step, event.statement, event.owner), (step, index, 1));
                        assert_eq!(event.disposition, Disposition::StorageDead);
                        assert_eq!(
                            event.instance.site,
                            ResourceId {
                                block: 1,
                                init_index: 1
                            }
                        );
                        println!("drop\n{}", event.instance.occurrence);
                    }
                    _ => {}
                }
            }
            if matches!(block.edge, Edge::Return) {
                println!("exit");
            }
        }
        assert!(drops.next().is_none(), "样例含意外的资源事件");
    }
}
