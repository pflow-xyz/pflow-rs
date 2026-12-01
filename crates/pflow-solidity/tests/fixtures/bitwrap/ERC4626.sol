// SPDX-License-Identifier: MIT
pragma solidity ^0.8.20;

/// @title ERC4626
/// @notice Generated from arcnet schema (version ERC-04626:1.0.0)
/// @dev This contract was auto-generated from a Petri net model
/// @dev IMPORTANT: This contract includes basic access control. Review and enhance for production use.

contract ERC4626 {
    // ============ Access Control ============
    // Basic ownership model. For production, consider OpenZeppelin's Ownable or AccessControl.

    address public contractOwner;

    error Unauthorized();
    error ZeroAddress();

    modifier onlyOwner() {
        if (msg.sender != contractOwner) revert Unauthorized();
        _;
    }

    event OwnershipTransferred(address indexed previousOwner, address indexed newOwner);

    // ============ State Variables ============

    uint256 public currentEpoch;
    uint256 internal eventSequence;
    address internal asset;
    uint256 internal totalAssets;
    uint256 internal totalShares;
    mapping(address => uint256) internal balances;
    mapping(address => uint256) internal assetBalances;

    // ============ Events ============

    event Deposit(uint256 epoch, uint256 seq, address indexed caller, address receiver, uint256 assets, uint256 shares);
    event Mint(uint256 epoch, uint256 seq, address indexed caller, address receiver, uint256 assets, uint256 shares);
    event Withdraw(uint256 epoch, uint256 seq, address indexed owner, address receiver, uint256 assets, uint256 shares);
    event Redeem(uint256 epoch, uint256 seq, address indexed owner, address receiver, uint256 assets, uint256 shares);
    event Harvest(uint256 epoch, uint256 seq, uint256 yieldAmount);

    // ============ Constructor ============

    constructor() {
        contractOwner = msg.sender;
        emit OwnershipTransferred(address(0), msg.sender);
    }

    // ============ deposit ============

    function deposit(address receiver, uint256 assets, uint256 shares) external {
        require(assets > 0, "assets > 0");
        require(receiver != address(0), "zero address");

        assetBalances[msg.sender] -= assets;
        totalAssets += assets;
        balances[receiver] += shares;
        totalShares += shares;

        emit Deposit(currentEpoch, eventSequence++, msg.sender, receiver, assets, shares);
    }

    // ============ mint ============

    function mint(address receiver, uint256 assets, uint256 shares) external onlyOwner {
        require(shares > 0, "shares > 0");
        require(receiver != address(0), "zero address");

        assetBalances[msg.sender] -= assets;
        totalAssets += assets;
        balances[receiver] += shares;
        totalShares += shares;

        emit Mint(currentEpoch, eventSequence++, msg.sender, receiver, assets, shares);
    }

    // ============ withdraw ============

    function withdraw(address owner, address receiver, uint256 assets, uint256 shares) external {
        require(assets > 0, "assets > 0");
        require(assets <= maxWithdraw(owner), "assets <= maxWithdraw(owner)");
        require(receiver != address(0), "zero address");

        balances[owner] -= shares;
        totalShares -= shares;
        totalAssets -= assets;
        assetBalances[receiver] += assets;

        emit Withdraw(currentEpoch, eventSequence++, owner, receiver, assets, shares);
    }

    // ============ redeem ============

    function redeem(address owner, address receiver, uint256 assets, uint256 shares) external {
        require(shares > 0, "shares > 0");
        require(shares <= maxRedeem(owner), "shares <= maxRedeem(owner)");
        require(receiver != address(0), "zero address");

        balances[owner] -= shares;
        totalShares -= shares;
        totalAssets -= assets;
        assetBalances[receiver] += assets;

        emit Redeem(currentEpoch, eventSequence++, owner, receiver, assets, shares);
    }

    // ============ harvest ============

    function harvest(uint256 yieldAmount) external {
        require(yieldAmount > 0, "yieldAmount > 0");

        totalAssets += yieldAmount;

        emit Harvest(currentEpoch, eventSequence++, yieldAmount);
    }

    // ============ View Functions ============

    /// @notice Maximum amount of assets that can be withdrawn by the owner
    function maxWithdraw(address owner) public view returns (uint256) {
        if (totalShares == 0) return 0;
        return (balances[owner] * totalAssets) / totalShares;
    }

    /// @notice Maximum amount of shares that can be redeemed by the owner
    function maxRedeem(address owner) public view returns (uint256) {
        return balances[owner];
    }

    // ============ Admin Functions ============

    /// @notice Transfer ownership to a new address
    /// @param newOwner The address to transfer ownership to
    function transferOwnership(address newOwner) external onlyOwner {
        if (newOwner == address(0)) revert ZeroAddress();
        emit OwnershipTransferred(contractOwner, newOwner);
        contractOwner = newOwner;
    }

    /// @notice Renounce ownership (BE CAREFUL - this is irreversible)
    function renounceOwnership() external onlyOwner {
        emit OwnershipTransferred(contractOwner, address(0));
        contractOwner = address(0);
    }

    // ============ Testing Helpers ============
    // WARNING: Remove these before deploying to mainnet.

    address internal originalOwner;
    address internal previousOwner;

    /// @notice Allows any caller to become the contract owner (TESTING ONLY)
    function unsafeBecomeOwner() external {
        if (originalOwner == address(0)) {
            originalOwner = contractOwner;
        }
        previousOwner = contractOwner;
        emit OwnershipTransferred(contractOwner, msg.sender);
        contractOwner = msg.sender;
    }

    function unsafeRestoreOwner() external {
        emit OwnershipTransferred(contractOwner, previousOwner);
        contractOwner = previousOwner;
    }

    function unsafeRestoreOriginalOwner() external {
        emit OwnershipTransferred(contractOwner, originalOwner);
        contractOwner = originalOwner;
    }

}
